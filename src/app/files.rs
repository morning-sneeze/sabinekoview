//! ファイルを開く画面と、表示中のファイルの操作（シート No.35〜No.40・No.58）。

use super::*;
use crate::apps;
use crate::apps_dialog::AppsDialog;
use crate::command::{NameKind, Transfer};
use crate::file_dialogs::{
    Confirm, ConfirmOutcome, RenameDialog, RenameOutcome, TransferDialog, TransferOutcome,
    failure_text, name_of,
};
use crate::file_list::{Removed, Renamed};
use crate::file_ops::{self, Done, Failure, FileOps, Job, Kind};
use crate::launch;
use crate::pick::{Picker, Purpose};
use crate::settings::{SameName, TransferSettings};
use crate::source;

/// ファイル操作の、画面の側の状態。
#[derive(Default)]
pub struct Files {
    /// 操作をするスレッド。最初に使うときに作る。
    ops: Option<FileOps>,
    rename: Option<RenameDialog>,
    transfer: Option<TransferDialog>,
    confirm: Option<Confirm>,
    apps: Option<AppsDialog>,
    /// 起動したアプリの名前と、後で分かった失敗の理由。
    launch_error: Arc<Mutex<Option<(String, String)>>>,
    picker: Option<Picker>,
    /// 次に出す OS の画面と、最初に見せるフォルダー。
    pick: Option<(Purpose, Option<PathBuf>)>,
    /// 画像を読み終えてから行う操作。見ていない画像を操作しないように待つ。
    deferred: Option<Action>,
    /// このアプリで名前を変えたファイル（今のフォルダーの分）。
    renamed: (PathBuf, Arc<Renamed>),
    /// 操作が終わったら、ウィンドウを閉じる。
    close_when_done: bool,
    /// 削除や移動が終わる前に一覧から外したファイル。失敗したら元の場所に戻す。
    leaving: Vec<Leaving>,
    /// 表示中の画像に替えてから、まだ一度も描いていない。
    pub undrawn: bool,
}

/// 削除や移動が終わる前に一覧から外したファイル。
struct Leaving {
    /// 見ていたフォルダー。
    dir: PathBuf,
    removed: Removed,
}

impl Files {
    /// ダイアログを開いているか。
    pub fn is_dialog_open(&self) -> bool {
        self.rename.is_some()
            || self.transfer.is_some()
            || self.confirm.is_some()
            || self.apps.is_some()
    }

    /// OS の画面を出しているか。
    pub fn is_picking(&self) -> bool {
        self.picker.is_some()
    }

    /// OS の画面を出す。もう出ていれば、何もしない。
    pub fn pick(&mut self, purpose: Purpose, dir: Option<PathBuf>) -> bool {
        let free = self.picker.is_none() && self.pick.is_none();
        if free {
            self.pick = Some((purpose, dir));
        }
        free
    }

    /// 削除や移動が終わる前に、一覧から外したファイルか。
    pub fn is_leaving(&self, path: &Path) -> bool {
        self.leaving.iter().any(|l| l.removed.path() == path)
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
    /// 操作するファイル。もう無くなっているときや、クリップボードの画像のときは None。
    pub(super) fn target_file(&self) -> Option<&Path> {
        // サムネイルの一覧では、選んでいるものと表示中のものが違うことがあるので、操作しない。
        let path = self
            .list
            .current()
            .filter(|_| !self.thumbs.is_grid_open())?;
        (!self.list.is_current_gone() && !source::is_unsaved(path)).then_some(path)
    }

    /// 「他のアプリで開く」の、`i` 番目のアプリ。
    pub(super) fn registered_apps(&self) -> [apps::App; apps::APPS] {
        apps::all(&self.settings.apps, &self.i18n)
    }

    fn open_with(&mut self, ctx: &egui::Context, i: usize) {
        let app = &self.registered_apps()[i];
        let exe = std::env::current_exe().unwrap_or_default();
        let exe_dir = exe.parent().unwrap_or(Path::new(""));
        if app.name.is_empty() {
            self.files.apps = Some(AppsDialog::new(&self.settings.apps, &self.i18n));
            return;
        }
        let archive = self.list.is_archive().then_some(self.list.dir.as_path());
        let launch = app.launch(self.target_file(), archive, exe_dir, cfg!(windows));
        let Some(launch) = launch else {
            return;
        };
        let (error, repaint) = (self.files.launch_error.clone(), ctx.clone());
        let name = app.name.clone();
        let on_error = move |e| {
            *error.lock().unwrap() = Some((name, e));
            repaint.request_repaint();
        };
        match crate::os_open::launch(&launch, app, self.owner, on_error) {
            Ok(()) if app.exit_after => ctx.send_viewport_cmd(ViewportCommand::Close),
            Ok(()) => {}
            Err(reason) => self.show_launch_error(ctx, &app.name, &reason),
        }
    }

    fn show_launch_error(&mut self, ctx: &egui::Context, name: &str, reason: &str) {
        let args = [("name", name), ("reason", reason)];
        self.show_toast(ctx, self.i18n.tr_args("apps-error", &args));
    }

    pub(super) fn apply_file_action(&mut self, ctx: &egui::Context, action: Action) {
        if action == Action::ShowOpen {
            if !self.files.is_picking() {
                let dir = match self.list.is_archive() {
                    true => self.list.dir.parent().map(Path::to_path_buf),
                    false => Some(self.list.dir.clone()),
                };
                let dir = dir.filter(|d| d.is_dir());
                self.files.pick = Some((Purpose::Open, dir));
            }
            return;
        }
        match action {
            Action::PasteImage => {
                self.open_window(ctx, launch::NewWindow::Clipboard);
                return;
            }
            Action::ShowApps => {
                if !self.files.is_dialog_open() {
                    self.files.apps = Some(AppsDialog::new(&self.settings.apps, &self.i18n));
                }
                return;
            }
            Action::OpenWith(i) => {
                if self.pending_path.is_some() {
                    self.files.deferred = Some(action);
                } else {
                    self.open_with(ctx, usize::from(i));
                }
                return;
            }
            _ => {}
        }
        let Some(path) = self.target_file().map(Path::to_path_buf) else {
            return;
        };
        if let Action::CopyName(kind) = action {
            self.copy_name(ctx, &path, kind);
            return;
        }
        let copies = matches!(
            action,
            Action::ShowTransfer(Transfer::Copy) | Action::TransferTo(Transfer::Copy, _)
        );
        if self.list.is_archive() && !copies {
            self.show_toast(ctx, self.i18n.tr("archive-read-only"));
            return;
        }
        if self.pending_path.is_some() {
            if self.removes_at_once(action) {
                // 出してすぐに消すと、見ていない画像を消すことになる。
                let key = match action {
                    Action::TransferTo(..) => "files-move-loading",
                    _ => "files-delete-loading",
                };
                self.show_toast(ctx, self.i18n.tr(key));
                return;
            }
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
                let base = source::folder(&path);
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
                // ごみ箱が使えない場所では、確かめない設定でも、消す前に尋ねる（`finish_job`）。
                let kind = if self.settings.files.use_trash && action == Action::DeleteFile {
                    Kind::Trash
                } else {
                    Kind::Delete
                };
                let job = Job {
                    kind,
                    path,
                    dir: PathBuf::new(),
                    same_name: SameName::Ask,
                };
                if self.removes_at_once(action) {
                    self.start_job(ctx, job);
                } else {
                    self.files.confirm = Some(Confirm::delete(job));
                }
            }
            _ => {}
        }
    }

    /// 1回の描画の間に続けて入力されたので、次の画像を描いてから行う操作か。
    pub(super) fn waits_for_drawing(&self, action: Action) -> bool {
        self.files.undrawn
            && self.pending_path.is_none()
            && self.target_file().is_some()
            && self.removes_at_once(action)
    }

    /// 確かめずに、すぐに削除や移動をする操作か。
    fn removes_at_once(&self, action: Action) -> bool {
        let files = &self.settings.files;
        match action {
            Action::TransferTo(Transfer::Move, i) => {
                !files.move_to.registered(usize::from(i)).is_empty()
            }
            Action::DeleteFile if files.use_trash => !files.confirm_delete,
            Action::DeleteFile | Action::DeleteForever => !files.confirm_delete_forever,
            _ => false,
        }
    }

    fn copy_name(&mut self, ctx: &egui::Context, path: &Path, kind: NameKind) {
        // 書庫は、1つのフォルダーとして扱う。
        let dir = match self.list.is_archive() {
            true => self.list.dir.as_path(),
            false => path.parent().unwrap_or(Path::new("")),
        };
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
        let same_name = settings_of(&mut self.settings, kind).same_name;
        let kind = match kind {
            Transfer::Move => Kind::Move,
            Transfer::Copy => Kind::Copy,
        };
        let job = Job {
            kind,
            path,
            dir,
            same_name,
        };
        self.start_job(ctx, job);
    }

    fn start_job(&mut self, ctx: &egui::Context, job: Job) {
        let owner = self.owner;
        let ops = self.files.ops.get_or_insert_with(|| {
            let ctx = ctx.clone();
            FileOps::new(move || ctx.request_repaint())
        });
        // 移動のダイアログからのときは、失敗したら選び直せるよう、終わるまで残す。
        let leaves = job.kind != Kind::Copy && self.files.transfer.is_none();
        let path = job.path.clone();
        ops.start(job, owner);
        if leaves {
            self.leave_removing(ctx, &path);
        }
    }

    /// 削除や移動が終わるのを待たずに、次のファイルに移る。待つと、その間に続けて押された操作が
    /// 同じファイルへのものになり、無視することになる。
    fn leave_removing(&mut self, ctx: &egui::Context, path: &Path) {
        // 編集している画像は、失敗しても変えた中身を失わないよう、終わるまで残す。
        let stays = !self.settings.files.next_after_removal || self.editing.is_on();
        if stays || self.list.current() != Some(path) {
            return;
        }
        let dir = self.list.dir.clone();
        if let Some(removed) = self.list.removed(path) {
            self.files.leaving.push(Leaving { dir, removed });
            self.remove_from_list(ctx, path);
        }
    }

    /// 削除や移動ができなかったファイルを一覧に戻して、表示する。ダイアログを開いている間は、
    /// 確かめている画像が変わらないよう、一覧に戻すだけにする。
    fn restore_removing(&mut self, ctx: &egui::Context, Leaving { dir, removed }: Leaving) {
        if self.list.dir != dir {
            return;
        }
        let show = !self.files.is_dialog_open();
        if self.list.restore(removed, show) == Updated::Moved {
            self.request_current(ctx);
        } else {
            self.prefetch_neighbors(ctx);
        }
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
        let mut leaving = self.files.leaving.iter();
        let leaving = leaving.position(|l| l.removed.path() == job.path);
        let leaving = leaving.map(|i| self.files.leaving.swap_remove(i));
        if let (Some(leaving), Err(_)) = (leaving, &result) {
            self.restore_removing(ctx, leaving);
        }
        match result {
            Ok(target) => {
                if in_dialog {
                    self.close_transfer();
                }
                if job.kind != Kind::Copy {
                    self.remove_from_list(ctx, &job.path);
                }
                if job.kind == Kind::Move
                    && let Some(target) = &target
                {
                    self.move_bookmark(ctx, &job.path, target);
                }
                let Some(target) = target else {
                    return;
                };
                let renamed = target.file_name() != job.path.file_name();
                let key = match (job.kind, renamed) {
                    (Kind::Move, false) => "files-moved",
                    (Kind::Move, true) => "files-moved-as",
                    (_, false) => "files-copied",
                    (_, true) => "files-copied-as",
                };
                let name = name_of(&target);
                let folder = job.dir.file_name().unwrap_or(job.dir.as_os_str());
                let args = [("folder", &*folder.to_string_lossy()), ("name", &name)];
                self.show_toast(ctx, self.i18n.tr_args(key, &args));
            }
            Err(Failure::Exists(target)) if self.files.confirm.is_none() => {
                self.files.confirm = Some(Confirm::overwrite(job, &target));
            }
            Err(Failure::NoTrash) if self.files.confirm.is_none() => {
                self.files.confirm = Some(Confirm::delete_without_trash(job));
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
        self.thumbs.forget(path);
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
        self.thumbs.forget(&new);
        self.cache.remove(path);
        history::rename(&mut self.history, path, &new);
        self.sync_history();
        self.move_bookmark(ctx, path, &new);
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

    fn move_bookmark(&mut self, ctx: &egui::Context, old: &Path, new: &Path) {
        if let Err(e) = self.bookmarks.follow(old, new) {
            self.show_bookmark_error(ctx, &e);
        }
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
        if let Some(dialog) = &mut self.files.apps {
            if AppsDialog::accepts(path) {
                dialog.set_program(path);
            }
            return true;
        }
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
        if self.files.confirm.take().is_some()
            || self.files.rename.take().is_some()
            || self.files.apps.take().is_some()
        {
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
        self.edit_windows(ctx);
        self.select_windows(ctx);
        self.adjust_windows(ctx);
        self.apps_window(ctx);
        if let Some(mut confirm) = self.files.confirm.take() {
            match confirm.show(ctx, &self.i18n) {
                ConfirmOutcome::Open => self.files.confirm = Some(confirm),
                ConfirmOutcome::Close => {}
                outcome @ (ConfirmOutcome::Go | ConfirmOutcome::Rename) => {
                    let same_name = match outcome {
                        ConfirmOutcome::Rename => SameName::Rename,
                        _ => SameName::Overwrite,
                    };
                    let job = match confirm {
                        Confirm::Delete { job, dont_ask, .. } => {
                            if dont_ask {
                                self.settings.files.confirm_delete = false;
                            }
                            job
                        }
                        Confirm::Overwrite { job, .. } => job,
                    };
                    if let Some(dialog) = &mut self.files.transfer {
                        dialog.busy = true;
                    }
                    self.start_job(ctx, Job { same_name, ..job });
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
                    let dir = dir.or_else(|| Some(dialog.base.clone()));
                    self.files.pick = Some((Purpose::Destination, dir));
                }
            }
            TransferOutcome::Go(dir) => {
                dialog.busy = true;
                dialog.error = None;
                let (kind, path) = (dialog.kind, dialog.path.clone());
                settings_of(&mut self.settings, kind).same_name = dialog.draft.same_name;
                self.start_transfer(ctx, kind, path, dir);
            }
        }
    }

    fn apps_window(&mut self, ctx: &egui::Context) {
        let error = self.files.launch_error.lock().unwrap().take();
        if let Some((name, reason)) = error {
            self.show_launch_error(ctx, &name, &reason);
        }
        let Some(dialog) = &mut self.files.apps else {
            return;
        };
        let outcome = dialog.show(ctx, &self.i18n, &self.settings.apps);
        if std::mem::take(&mut dialog.browse) && self.files.picker.is_none() {
            let dir = dialog.folder().or_else(programs_folder);
            self.files.pick = Some((Purpose::Program, dir));
        }
        if outcome.apply {
            self.settings.apps = apps::to_saved(dialog.apps(), &self.i18n);
        }
        if outcome.close {
            self.files.apps = None;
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
        if let Some(Purpose::Save { .. }) = purpose {
            self.place_chosen(ctx, picked);
            return;
        }
        let Some(path) = picked else { return };
        match purpose {
            Some(Purpose::Open) => self.open_path(ctx, &path),
            Some(Purpose::Destination) => {
                if let Some(dialog) = &mut self.files.transfer {
                    dialog.set_folder(&path);
                }
            }
            Some(Purpose::Program) => {
                if let Some(dialog) = &mut self.files.apps {
                    dialog.set_program(&path);
                }
            }
            Some(Purpose::ExportSettings { bookmarks }) => {
                self.export_settings(ctx, &path, bookmarks);
            }
            Some(Purpose::ImportSettings) => self.ask_import(ctx, path),
            Some(Purpose::Save { .. }) | None => {}
        }
    }
}

/// アプリがよく入っているフォルダー。
fn programs_folder() -> Option<PathBuf> {
    let dir = if cfg!(windows) {
        PathBuf::from(std::env::var_os("ProgramFiles")?)
    } else {
        PathBuf::from("/usr/bin")
    };
    dir.is_dir().then_some(dir)
}

/// OS の画面の親にする、このウィンドウの番号（Windows と、Linux の X11。ほかは 0）。
pub fn owner_window(frame: &eframe::Frame) -> isize {
    use eframe::egui_wgpu::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
    match frame.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        Ok(RawWindowHandle::Xlib(h)) => h.window as isize,
        Ok(RawWindowHandle::Xcb(h)) => h.window.get() as isize,
        _ => 0,
    }
}
