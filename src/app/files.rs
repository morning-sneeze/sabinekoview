//! ファイルを開く画面と、表示中のファイルの操作（シート No.35〜No.40・No.58）。

use super::*;
use crate::command::{NameKind, Transfer};
use crate::file_dialogs::{
    Confirm, ConfirmOutcome, RenameDialog, RenameOutcome, TransferDialog, TransferOutcome,
    failure_text,
};
use crate::file_list::Renamed;
use crate::file_ops::{self, Done, Failure, FileOps, Job, Kind};
use crate::pick::{Picker, Purpose};
use crate::settings::TransferSettings;

/// ファイル操作の、画面の側の状態。
#[derive(Default)]
pub struct Files {
    /// 操作をするスレッド。最初に使うときに作る。
    ops: Option<FileOps>,
    rename: Option<RenameDialog>,
    transfer: Option<TransferDialog>,
    confirm: Option<Confirm>,
    picker: Option<Picker>,
    /// 次に出す OS の画面と、最初に見せるフォルダー。
    pick: Option<(Purpose, Option<PathBuf>)>,
    /// 画像を読み終えてから行う操作。見ていない画像を操作しないように待つ。
    deferred: Option<Action>,
    /// このアプリで名前を変えたファイル（今のフォルダーの分）。
    renamed: (PathBuf, Arc<Renamed>),
    /// 操作が終わったら、ウィンドウを閉じる。
    close_when_done: bool,
}

impl Files {
    /// ダイアログを開いているか。
    pub fn is_dialog_open(&self) -> bool {
        self.rename.is_some() || self.transfer.is_some() || self.confirm.is_some()
    }

    /// OS の画面を出しているか。
    pub fn is_picking(&self) -> bool {
        self.picker.is_some()
    }

    pub fn cancel_deferred(&mut self) {
        self.deferred = None;
    }
}

fn settings_of(settings: &mut Settings, kind: Transfer) -> &mut TransferSettings {
    match kind {
        Transfer::Move => &mut settings.files.move_to,
        Transfer::Copy => &mut settings.files.copy_to,
    }
}

impl SabiApp {
    /// 操作するファイル。もう無くなっていれば None。
    pub(super) fn target_file(&self) -> Option<&Path> {
        self.list.current().filter(|_| !self.list.is_current_gone())
    }

    pub(super) fn apply_file_action(&mut self, ctx: &egui::Context, action: Action) {
        if action == Action::ShowOpen {
            if !self.files.is_picking() {
                let dir = Some(self.list.dir.clone()).filter(|d| d.is_dir());
                self.files.pick = Some((Purpose::Open, dir));
            }
            return;
        }
        let Some(path) = self.target_file().map(Path::to_path_buf) else {
            return;
        };
        if let Action::CopyName(kind) = action {
            self.copy_name(ctx, &path, kind);
            return;
        }
        if self.pending_path.is_some() {
            // 次の画像がまだ出ていない。出してから行う。
            self.files.deferred = Some(action);
            return;
        }
        if self.files.is_dialog_open() || self.is_operating(&path) {
            return;
        }
        match action {
            Action::ShowRename => self.files.rename = Some(RenameDialog::new(path)),
            Action::ShowTransfer(kind) => self.show_transfer(kind, path),
            Action::TransferTo(kind, i) => {
                let base = path.parent().unwrap_or(Path::new(""));
                let settings = settings_of(&mut self.settings, kind);
                let dir = file_ops::resolve_dir(settings.registered(usize::from(i)), base);
                let Some(dir) = dir else {
                    // 登録していなければ、登録できるようにダイアログを出す。
                    settings.use_registered = true;
                    self.show_transfer(kind, path);
                    return;
                };
                self.start_transfer(ctx, kind, path, dir);
            }
            Action::DeleteFile | Action::DeleteForever => {
                let trash = self.settings.files.use_trash && action == Action::DeleteFile;
                let job = Job {
                    kind: if trash { Kind::Trash } else { Kind::Delete },
                    path,
                    dir: PathBuf::new(),
                    overwrite: false,
                };
                if self.settings.files.confirm_delete {
                    self.files.confirm = Some(Confirm::Delete(job));
                } else {
                    self.start_job(ctx, job);
                }
            }
            _ => {}
        }
    }

    fn copy_name(&mut self, ctx: &egui::Context, path: &Path, kind: NameKind) {
        let dir = path.parent().unwrap_or(Path::new(""));
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
        let text = match kind {
            NameKind::File => name(path),
            NameKind::FilePath => None,
            // ドライブの直下では、名前が無いのでパスにする。
            NameKind::Folder => Some(name(dir).unwrap_or_else(|| dir.display().to_string())),
            NameKind::FolderPath => Some(dir.display().to_string()),
        };
        let text = text.unwrap_or_else(|| path.display().to_string());
        self.show_toast(ctx, self.i18n.tr_args("name-copied", &[("text", &text)]));
        ctx.copy_text(text);
    }

    fn show_transfer(&mut self, kind: Transfer, path: PathBuf) {
        let settings = settings_of(&mut self.settings, kind);
        self.files.transfer = Some(TransferDialog::new(kind, path, settings));
    }

    fn start_transfer(&mut self, ctx: &egui::Context, kind: Transfer, path: PathBuf, dir: PathBuf) {
        let overwrite = !settings_of(&mut self.settings, kind).confirm;
        let kind = match kind {
            Transfer::Move => Kind::Move,
            Transfer::Copy => Kind::Copy,
        };
        let job = Job {
            kind,
            path,
            dir,
            overwrite,
        };
        self.start_job(ctx, job);
    }

    fn start_job(&mut self, ctx: &egui::Context, job: Job) {
        let owner = self.owner;
        let ops = self.files.ops.get_or_insert_with(|| {
            let ctx = ctx.clone();
            FileOps::new(move || ctx.request_repaint())
        });
        ops.start(job, owner);
    }

    fn is_operating(&self, path: &Path) -> bool {
        self.files.ops.as_ref().is_some_and(|o| o.is_running(path))
    }

    /// 閉じようとしたとき：操作の途中なら、終わるまで待つ。最小化中も呼ぶこと。
    pub(super) fn follow_file_ops(&mut self, ctx: &egui::Context) {
        while let Some(done) = self.files.ops.as_mut().and_then(FileOps::try_recv) {
            self.finish_job(ctx, done);
        }
        let busy = self.files.ops.as_ref().is_some_and(FileOps::is_busy);
        if busy && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.files.close_when_done = true;
            self.show_toast(ctx, self.i18n.tr("files-closing"));
        } else if !busy && std::mem::take(&mut self.files.close_when_done) {
            // 上書きの確認などが要るときは、閉じずに尋ねる。
            if !self.files.is_dialog_open() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    /// 1つの操作が終わった。
    fn finish_job(&mut self, ctx: &egui::Context, Done { job, result }: Done) {
        let in_dialog = matches!(job.kind, Kind::Move | Kind::Copy)
            && self
                .files
                .transfer
                .as_ref()
                .is_some_and(|d| d.busy && d.path == job.path);
        if let (true, Some(dialog)) = (in_dialog, &mut self.files.transfer) {
            dialog.busy = false;
        }
        match result {
            Ok(()) => {
                if in_dialog {
                    self.close_transfer();
                }
                if job.kind != Kind::Copy {
                    self.remove_from_list(ctx, &job.path);
                }
                let key = match job.kind {
                    Kind::Move => "files-moved",
                    Kind::Copy => "files-copied",
                    Kind::Trash | Kind::Delete => return,
                };
                let folder = job.dir.file_name().unwrap_or(job.dir.as_os_str());
                let args = [("folder", &*folder.to_string_lossy())];
                self.show_toast(ctx, self.i18n.tr_args(key, &args));
            }
            Err(Failure::Exists(target)) if self.files.confirm.is_none() => {
                self.files.confirm = Some(Confirm::overwrite(job, &target));
            }
            Err(Failure::Canceled) => {}
            Err(failure) => {
                let text = failure_text(&self.i18n, &failure);
                match &mut self.files.transfer {
                    Some(dialog) if in_dialog => dialog.error = Some(text),
                    _ => self.show_toast(ctx, text),
                }
            }
        }
    }

    /// 削除・移動したファイルを一覧から外し、設定に従って次のファイルに移る。
    fn remove_from_list(&mut self, ctx: &egui::Context, path: &Path) {
        self.cache.remove(path);
        self.pages.forget(path);
        let keep = !self.settings.files.next_after_removal;
        if self.list.remove(path, keep) == Updated::Moved {
            self.direction = 1;
            if self.list.current().is_some() {
                self.request_current(ctx);
            } else {
                self.clear_image();
                self.error = Some(self.empty_folder_text());
            }
        } else {
            self.prefetch_neighbors(ctx);
        }
    }

    /// 名前を変えて、一覧と表示中の画像の覚えも直す。
    fn rename_file(&mut self, ctx: &egui::Context, path: &Path, name: &str) -> Result<(), Failure> {
        let new = file_ops::rename(path, name)?;
        self.pages.forget(path);
        self.pages.forget(&new);
        self.cache.remove(path);
        if self.files.renamed.0 != self.list.dir {
            self.files.renamed = (self.list.dir.clone(), Arc::default());
        }
        // 並べ方の条件が変わるので、見張りの係が一覧を読み直す。
        Arc::make_mut(&mut self.files.renamed.1).add(path, &new);
        let shown = self.list.current() == Some(path);
        self.list.rename(path, &new);
        if shown {
            self.rename_shown(ctx, Some(path), &new);
        }
        Ok(())
    }

    /// 並べ方の条件に入れる、名前を変えたファイルの覚え。
    pub(super) fn renamed_files(&self) -> Arc<Renamed> {
        let (dir, renamed) = &self.files.renamed;
        if *dir != self.list.dir || renamed.from.is_empty() {
            return Arc::default();
        }
        let keep_place = !self.settings.files.sort_after_rename;
        if renamed.keep_place == keep_place {
            return renamed.clone();
        }
        Arc::new(Renamed {
            keep_place,
            ..(**renamed).clone()
        })
    }

    /// 並べ直すとき：名前を変える前の場所を忘れる。
    pub(super) fn forget_renamed(&mut self) {
        self.files.renamed = Default::default();
    }

    /// ドロップされたものを、開いているダイアログに渡す。渡したら true。
    pub(super) fn drop_on_dialog(&mut self, path: &Path) -> bool {
        match &mut self.files.transfer {
            Some(dialog) if !dialog.busy && self.files.confirm.is_none() => {
                // ファイルなら、そのフォルダーにする。
                let dir = if path.is_dir() {
                    Some(path)
                } else {
                    path.parent()
                };
                if let Some(dir) = dir {
                    dialog.set_folder(dir);
                }
                true
            }
            _ => self.files.is_dialog_open(),
        }
    }

    /// ダイアログを閉じて、直した登録フォルダーなどを覚える。
    fn close_transfer(&mut self) {
        if let Some(dialog) = self.files.transfer.take() {
            let settings = settings_of(&mut self.settings, dialog.kind);
            *settings = dialog.draft;
            while settings.registered.last().is_some_and(String::is_empty) {
                settings.registered.pop();
            }
        }
    }

    /// いちばん手前のダイアログを閉じる。無ければ false。
    pub(super) fn close_file_dialog(&mut self) -> bool {
        if self.files.confirm.take().is_some() || self.files.rename.take().is_some() {
            return true;
        }
        let open = self.files.transfer.is_some();
        self.close_transfer();
        open
    }

    /// ダイアログを出し、OS の画面で選んだものを受け取る。
    pub(super) fn file_windows(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.pending_path.is_none()
            && let Some(action) = self.files.deferred.take()
        {
            self.apply_file_action(ctx, action);
        }
        self.follow_picker(ctx, frame);
        if let Some(confirm) = self.files.confirm.take() {
            match confirm.show(ctx, &self.i18n) {
                ConfirmOutcome::Open => self.files.confirm = Some(confirm),
                ConfirmOutcome::Close => {}
                ConfirmOutcome::Go => {
                    let (Confirm::Delete(job) | Confirm::Overwrite { job, .. }) = confirm;
                    if let Some(dialog) = &mut self.files.transfer {
                        dialog.busy = true;
                    }
                    self.start_job(
                        ctx,
                        Job {
                            overwrite: true,
                            ..job
                        },
                    );
                }
            }
            return;
        }
        if let Some(mut dialog) = self.files.rename.take() {
            match dialog.show(ctx, &self.i18n) {
                RenameOutcome::Close => return,
                RenameOutcome::Open => {}
                RenameOutcome::Rename(name) => {
                    match self.rename_file(ctx, &dialog.path.clone(), &name) {
                        Ok(()) => return,
                        Err(e) => dialog.error = Some(failure_text(&self.i18n, &e)),
                    }
                }
            }
            self.files.rename = Some(dialog);
        }
        let Some(dialog) = &mut self.files.transfer else {
            return;
        };
        match dialog.show(ctx, &self.i18n) {
            TransferOutcome::Open => {}
            TransferOutcome::Close => self.close_transfer(),
            TransferOutcome::Browse(dir) => {
                if self.files.picker.is_none() {
                    let dir = dir.or_else(|| dialog.path.parent().map(Path::to_path_buf));
                    self.files.pick = Some((Purpose::Destination, dir));
                }
            }
            TransferOutcome::Go(dir) => {
                dialog.busy = true;
                dialog.error = None;
                let (kind, path) = (dialog.kind, dialog.path.clone());
                settings_of(&mut self.settings, kind).confirm = dialog.draft.confirm;
                self.start_transfer(ctx, kind, path, dir);
            }
        }
    }

    fn follow_picker(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if let Some((purpose, dir)) = self.files.pick.take()
            && self.files.picker.is_none()
        {
            let picker = Picker::start(frame, ctx, &self.i18n, purpose, dir);
            self.files.picker = Some(picker);
        }
        let Some(picked) = self.files.picker.as_ref().and_then(Picker::try_finish) else {
            return;
        };
        let purpose = self.files.picker.take().map(|p| p.purpose);
        let Some(path) = picked else { return };
        match purpose {
            Some(Purpose::Open) => self.open_path(ctx, &path),
            Some(Purpose::Destination) => {
                if let Some(dialog) = &mut self.files.transfer {
                    dialog.set_folder(&path);
                }
            }
            None => {}
        }
    }
}

/// OS の画面の親にする、このウィンドウの番号（Windows だけ。ほかは 0）。
pub fn owner_window(frame: &eframe::Frame) -> isize {
    #[cfg(windows)]
    {
        use eframe::egui_wgpu::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = frame.window_handle()
            && let RawWindowHandle::Win32(h) = handle.as_raw()
        {
            return h.hwnd.get();
        }
    }
    let _ = frame;
    0
}
