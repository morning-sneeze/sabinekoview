//! 表示中の画像の編集と保存（シート No.41・No.51・No.62）。加工と保存は、別のスレッドで行う。

use super::*;
use crate::edit::{self, Document, Edit, EditSettings, Op, State};
use crate::pick::{self, Purpose};
use crate::save::{self, Content, Failure, Format, SaveSettings};
use crate::save_dialog::{ConfirmSave, Outcome, SaveDialog, Unsaved, UnsavedOutcome, failure_text};
use std::collections::VecDeque;

/// 画像の編集の、画面の側の状態。
#[derive(Default)]
pub struct Editing {
    /// 編集している画像。編集していなければ None。
    edit: Option<Box<Edit>>,
    /// 行う順に待っている加工。
    queue: VecDeque<Step>,
    working: Option<Working>,
    saving: Option<Saving>,
    pub(super) dialog: Option<SaveDialog>,
    pub(super) confirm: Option<(ConfirmSave, SaveJob)>,
    pub(super) unsaved: Option<(Unsaved, Pending)>,
    /// 設定を選び終えて、保存する場所を選んでいる。
    choosing: Option<(Format, SaveSettings)>,
    /// 加工や保存が終わってからすること。
    after_work: Option<Pending>,
    /// 保存できたらすること。保存をやめたら、これもやめる。
    after_save: Option<Pending>,
}

/// 画像から離れる操作。保存していない変更があれば、尋ねてから行う。
#[derive(Debug, Clone, PartialEq)]
pub enum Pending {
    Action(Action),
    Open(PathBuf),
    Close,
}

#[derive(Debug, Clone)]
pub enum Step {
    Op(Op),
    Undo,
    Redo,
    /// 表示の条件が変わったので、画面用の画像を作り直す。
    Refresh,
}

/// 裏で行っている加工。
struct Working {
    /// 始めたときに表示していた画像。別の画像に替わっていたら、結果は捨てる。
    base: (PathBuf, u64),
    rx: Receiver<Result<Made, String>>,
    moves_pixels: bool,
}

struct Made {
    /// 編集を始めたとき：元の画像。
    opened: Option<(Arc<Document>, State)>,
    state: State,
    /// 新しい段階（元に戻したときや、表示だけを作り直したときは false）。
    is_new: bool,
    image: LoadedImage,
}

/// 保存する内容。
pub struct SaveJob {
    path: PathBuf,
    format: Format,
    settings: SaveSettings,
}

struct Saving {
    base: (PathBuf, u64),
    path: PathBuf,
    /// 保存した段階（編集していなければ None）。
    state: Option<State>,
    rx: Receiver<Result<(), Failure>>,
}

/// 編集を始める前の画像を、別のスレッドで読むためのもの。
pub(super) struct Opener {
    path: PathBuf,
    plain: bool,
    turns: u8,
    animated: bool,
    shown: ShownImage,
}

impl Opener {
    pub(super) fn open(self) -> Result<(Document, State), String> {
        let shown = self.shown;
        let read = || shown.read().and_then(output::pixels);
        edit::open(&self.path, self.plain, self.turns, self.animated, read)
    }
}

impl Editing {
    pub fn is_dialog_open(&self) -> bool {
        self.dialog.is_some() || self.confirm.is_some() || self.unsaved.is_some()
    }

    pub fn is_on(&self) -> bool {
        self.edit.is_some()
    }

    /// 編集している画像の解像度。編集していなければ None。
    pub fn dpi(&self) -> Option<Option<(f32, f32)>> {
        self.edit.as_ref().map(|e| e.state().dpi)
    }

    /// 編集を始めたときの大きさ。
    pub fn original_size(&self) -> Option<(u32, u32)> {
        self.edit.as_ref().map(|e| e.original)
    }

    /// 画像から離れる用意ができているか（保存する場所を選んでいる間などは、できない）。
    pub fn can_leave(&self) -> bool {
        self.choosing.is_none() && self.saving.is_none()
    }

    pub(super) fn is_working(&self) -> bool {
        self.working.is_some() || !self.queue.is_empty()
    }

    /// 保存していない変更があるか。
    pub fn is_changed(&self) -> bool {
        self.edit.as_ref().is_some_and(|e| e.is_changed())
    }

    /// 保存しないで離れると、失って困る変更があるか。
    pub fn needs_saving(&self, settings: &SaveSettings) -> bool {
        let edit = self.edit.as_ref();
        edit.is_some_and(|e| e.needs_saving(settings.ignore_turns))
    }

    /// 保存するかを尋ねていて、離れるのを待っている。
    pub fn is_asking(&self) -> bool {
        self.unsaved.is_some()
    }

    /// 尋ねているか、加工や保存が終わるのを待っていて、まだ離れていない。
    pub fn is_leaving(&self) -> bool {
        self.is_asking() || self.after_work.is_some() || self.after_save.is_some()
    }

    /// 編集している画像と、その今の段階。編集していなければ None。
    pub(super) fn current(&self) -> Option<(Arc<Document>, State)> {
        let edit = self.edit.as_ref()?;
        Some((edit.doc.clone(), edit.state().clone()))
    }

    /// 画面に出してある `state` を、`base` の次の段階にする。
    pub(super) fn adopt(
        &mut self,
        base: (Arc<Document>, State),
        state: State,
        limits: &EditSettings,
    ) {
        let edit = self
            .edit
            .get_or_insert_with(|| Box::new(Edit::new(base.0, base.1)));
        let old = edit.push(state, limits);
        std::thread::spawn(move || drop(old));
    }

    pub fn can_undo(&self) -> bool {
        self.edit.as_ref().is_some_and(|e| e.undone().is_some())
    }

    pub fn can_redo(&self) -> bool {
        self.edit.as_ref().is_some_and(|e| e.redone().is_some())
    }

    /// ステータスバーに出す、裏でしていること（翻訳のキー）。
    pub fn busy_key(&self) -> Option<&'static str> {
        if self.saving.is_some() {
            Some("status-saving")
        } else {
            self.is_working().then_some("status-editing")
        }
    }

    /// 編集をやめる。大きなメモリの解放は時間がかかるので、画面のスレッドでは行わない。
    fn stop(&mut self) {
        self.queue.clear();
        self.working = None;
        if let Some(edit) = self.edit.take() {
            std::thread::spawn(move || drop(edit));
        }
    }
}

/// 表示中の画像から離れることになる操作か。
fn leaves(action: Action, sliding: bool) -> bool {
    use Action::*;
    match action {
        Next | Prev | LeftFile | RightFile | OneBack | OneForward | First | Last | SkipNext
        | SkipPrev | RandomFile | Folder(_) | GoTo(_) | OpenHistory(_) | OpenBookmark(_)
        | Reload | CloseImage => true,
        ShowSlide | ToggleSlide => !sliding,
        _ => changes_file(action),
    }
}

/// 表示中のファイルを、動かしたり消したりする操作か。
fn changes_file(action: Action) -> bool {
    matches!(
        action,
        Action::DeleteFile
            | Action::DeleteForever
            | Action::ShowTransfer(Transfer::Move)
            | Action::TransferTo(Transfer::Move, _)
    )
}

impl SabiApp {
    /// 編集できる画像を出しているか。
    pub(super) fn can_edit(&self) -> bool {
        self.image.is_some()
            && self.editing.choosing.is_none()
            && self.pending_path.is_none()
            && self.opening.is_none()
            && !self.thumbs.is_grid_open()
            && !self.adjusting.is_open()
    }

    pub(super) fn apply_edit_action(&mut self, ctx: &egui::Context, action: Action) {
        if !self.can_edit() {
            return;
        }
        match action {
            Action::Edit(quick) => self.start_step(ctx, Step::Op(Op::Quick(quick))),
            Action::Undo => self.start_step(ctx, Step::Undo),
            Action::Redo => self.start_step(ctx, Step::Redo),
            Action::Save => self.save(ctx),
            Action::SaveAs => self.show_save_as(),
            _ => {}
        }
    }

    pub(super) fn start_step(&mut self, ctx: &egui::Context, step: Step) {
        // 探していたフォルダーに移って、編集した画像が替わってしまわないようにする。
        self.folder_search = None;
        self.editing.queue.push_back(step);
        self.run_queue(ctx);
    }

    /// 今の画像を、別のスレッドで読む用意。
    pub(super) fn opener(&self, ctx: &egui::Context) -> Option<Opener> {
        let img = self.image.as_ref()?;
        let still = img.stream.is_none();
        Some(Opener {
            path: img.path.clone(),
            plain: still
                && img.partner.is_none()
                && !img.source.as_ref().is_some_and(Source::is_drawing),
            turns: img.quarter_turns,
            animated: !still,
            shown: self.shown_image(ctx)?,
        })
    }

    /// 待っているものより先に行う（`run_queue` を呼ぶと始まる）。
    pub(super) fn step_first(&mut self, step: Step) {
        self.folder_search = None;
        self.editing.queue.push_front(step);
    }

    /// 待っている加工を、1つ始める。
    pub(super) fn run_queue(&mut self, ctx: &egui::Context) {
        while self.editing.working.is_none() && !self.selecting.is_changing() {
            let Some(step) = self.editing.queue.pop_front() else {
                return;
            };
            let Some(img) = &self.image else {
                self.editing.queue.clear();
                return;
            };
            let edit = self.editing.edit.as_ref();
            let current = edit.map(|e| (e.doc.clone(), e.state().clone()));
            let (target, op) = match step {
                Step::Op(op) => (current.map(|c| c.1), Some(op)),
                Step::Undo => (edit.and_then(|e| e.undone()).cloned(), None),
                Step::Redo => (edit.and_then(|e| e.redone()).cloned(), None),
                Step::Refresh => (current.map(|c| c.1), None),
            };
            if target.is_none() && op.is_none() {
                continue; // 戻るものが無い。
            }
            let moves_pixels = op.as_ref().is_some_and(Op::moves_pixels);
            let doc = edit.map(|e| e.doc.clone());
            let opener = match target {
                Some(_) => None,
                None => self.opener(ctx),
            };
            let look = img.look();
            let base = (img.path.clone(), img.version);
            let options = self.load_options(ctx);
            let prescale = self.prescale_same(ctx, self.image_area);
            let (tx, rx) = channel();
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let make = || {
                    let (doc, state, opened) = match (doc, target, opener) {
                        (Some(doc), Some(state), _) => (doc, state, None),
                        (_, _, Some(opener)) => {
                            let (doc, state) = opener.open()?;
                            let doc = Arc::new(doc);
                            (doc.clone(), state.clone(), Some((doc, state)))
                        }
                        _ => return Err("no image".to_owned()),
                    };
                    let is_new = op.is_some();
                    let state = match &op {
                        Some(op) => state.apply(op, &doc),
                        None => state,
                    };
                    let shown = doc.shown(&state.image);
                    let image =
                        loader::from_pixels(&repaint, look, state.id, shown, &options, &prescale);
                    Ok(Made {
                        opened,
                        state,
                        is_new,
                        image,
                    })
                };
                let _ = tx.send(loader::catch_panic(make));
                repaint.request_repaint();
            });
            self.editing.working = Some(Working {
                base,
                rx,
                moves_pixels,
            });
        }
    }

    /// 今の倍率と位置のまま描き直すときの、画面用の拡大縮小の条件。
    pub(super) fn prescale_same(&self, ctx: &egui::Context, area: Rect) -> PrescaleFn {
        let rules = self.scale_rules(ctx);
        let (fit, view) = (self.fit(), self.view);
        Arc::new(move |width, height| {
            let mut view = view;
            let rect = view.image_rect(vec2(width as f32, height as f32), area, &fit);
            let rect = snap_rect(rect, rules.ppp);
            let manual = view.manual_zoom.is_some();
            let params = rules.plan((width, height), rect, area, manual)?.params;
            let same = (params.dst_width, params.dst_height) == (width, height);
            (!same || !loader::uploads_original(width, height, rules.max_side)).then_some(params)
        })
    }

    /// 終わった加工と保存を受け取る。最小化中も呼ぶこと。
    pub(super) fn follow_edit(&mut self, ctx: &egui::Context) {
        self.poll_working(ctx);
        self.poll_saving(ctx);
        self.follow_clip(ctx);
        if !self.editing.is_working()
            && !self.selecting.is_changing()
            && !self.adjusting.is_committing()
            && self.editing.saving.is_none()
            && self.editing.choosing.is_none()
            && let Some(pending) = self.editing.after_work.take()
        {
            self.resume(ctx, pending);
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && self.guard(ctx, Pending::Close) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
    }

    /// 表示中の画像が、`base` のときのままか。
    pub(super) fn still_shows(&self, base: &(PathBuf, u64)) -> bool {
        let img = self.image.as_ref();
        img.is_some_and(|i| i.path == base.0 && i.version == base.1)
    }

    fn poll_working(&mut self, ctx: &egui::Context) {
        let Some(working) = &self.editing.working else {
            return;
        };
        let result = match working.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("stopped".to_owned()),
        };
        let Some(working) = self.editing.working.take() else {
            return;
        };
        if !self.still_shows(&working.base) || self.pending_path.is_some() {
            self.editing.queue.clear();
            return;
        }
        match result {
            Ok(made) => {
                if let Some((doc, state)) = made.opened {
                    self.editing.edit = Some(Box::new(Edit::new(doc, state)));
                }
                if let Some(edit) = &mut self.editing.edit {
                    if made.is_new {
                        let old = edit.push(made.state, &self.settings.edit);
                        std::thread::spawn(move || drop(old));
                    } else {
                        edit.go_to(made.state.id);
                    }
                }
                self.show_image(ctx, made.image);
                if working.moves_pixels {
                    self.selecting.selection.set(None);
                }
            }
            Err(reason) => {
                self.editing.queue.clear();
                self.editing.after_work = None;
                let args = [("reason", reason.as_str())];
                self.show_toast(ctx, self.i18n.tr_args("edit-error", &args));
            }
        }
        self.run_queue(ctx);
    }

    /// ファイルを読んだままの画像に替わったら、編集を終える（`show_image` から呼ぶ）。
    pub(super) fn follow_shown(&mut self) {
        if self.image.as_ref().is_none_or(|img| img.version == 0) {
            self.editing.stop();
        }
    }

    /// 画像から離れてよければ false。離れる前に尋ねるときや、加工の途中なら、`pending` を覚えて true。
    pub(super) fn guard(&mut self, ctx: &egui::Context, pending: Pending) -> bool {
        let changing = self.selecting.is_changing() || self.adjusting.is_committing();
        let editing = &mut self.editing;
        if changing
            || editing.is_working()
            || editing.saving.is_some()
            || editing.choosing.is_some()
        {
            editing.after_work = Some(pending);
            return true;
        }
        if editing.dialog.is_some() || editing.confirm.is_some() || self.adjusting.is_open() {
            // 保存や加工のダイアログを出している間は、ホイールなどで画像を替えない。
            if matches!(pending, Pending::Action(_)) {
                return true;
            }
            self.close_edit_dialog();
            self.close_adjusting();
        }
        if !self.settings.save.confirm_unsaved || !self.editing.needs_saving(&self.settings.save) {
            return false;
        }
        let dialog = Unsaved {
            overwrite: self.overwrite_target(),
            name: match &self.image {
                Some(img) => self.shown_name(&img.path, false),
                None => String::new(),
            },
            dont_ask: false,
        };
        self.editing.unsaved = Some((dialog, pending));
        // 最小化したまま閉じようとしたとき、尋ねているのが見えるようにする。
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
        true
    }

    /// `action` を、画像から離れる前に尋ねるために止めたら true。
    pub(super) fn guard_action(&mut self, ctx: &egui::Context, action: Action) -> bool {
        leaves(action, self.slide.is_some()) && self.guard(ctx, Pending::Action(action))
    }

    /// 止めていた操作を行う。
    fn resume(&mut self, ctx: &egui::Context, pending: Pending) {
        match pending {
            Pending::Action(action) => self.apply(ctx, action),
            Pending::Open(path) => {
                // エクスプローラーから開いたものなら、並び順を読むのは、開いたあと。
                let from = self.from_explorer.take().filter(|f| f.0 == path);
                self.open_path(ctx, &path);
                if !self.editing.is_leaving() {
                    self.from_explorer = from;
                }
            }
            Pending::Close => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }

    /// 変更を捨てて、止めていた操作を行う。
    fn discard(&mut self, ctx: &egui::Context, pending: Pending) {
        self.editing.stop();
        let shown = self.image.as_ref().map(|img| img.path.clone());
        if matches!(pending, Pending::Action(a) if changes_file(a)) {
            // ファイルの操作をやめたときのために、先に元の画像に戻す。
            self.request_current(ctx);
        }
        let closing = pending == Pending::Close;
        self.resume(ctx, pending);
        // 一覧の端などで移らなかったら、元の画像に戻す。
        let stays = self.image.as_ref().is_some_and(|img| img.version != 0)
            && self.pending_path.is_none()
            && self.opening.is_none()
            && shown.as_deref() == self.list.current();
        if stays && !closing {
            self.request_current(ctx);
        }
    }

    /// 上書きで保存できるなら、そのファイル。
    fn overwrite_target(&self) -> Option<PathBuf> {
        let path = self.target_file()?;
        let img = self.image.as_ref()?;
        let animated = match &self.editing.edit {
            Some(edit) => edit.doc.animated,
            None => img.is_animated(),
        };
        let usable = !self.list.is_archive()
            && img.path == path
            && img.partner.is_none()
            && !animated
            && Format::of(path).is_some();
        usable.then(|| path.to_path_buf())
    }

    /// 保存する前に知らせておくこと（翻訳のキー）。
    fn save_notes(&self) -> Vec<&'static str> {
        let mut notes = Vec::new();
        let doc = self.editing.edit.as_ref().map(|e| &e.doc);
        let animated = match (doc, &self.image) {
            (Some(doc), _) => doc.animated,
            (None, img) => img.as_ref().is_some_and(|i| i.is_animated()),
        };
        if animated {
            notes.push("save-note-animated");
        }
        if doc.is_some_and(|d| d.deep) {
            notes.push("save-note-deep");
        }
        notes
    }

    /// 上書き保存。
    fn save(&mut self, ctx: &egui::Context) {
        let Some(path) = self.overwrite_target() else {
            self.show_save_as();
            return;
        };
        let Some(format) = Format::of(&path) else {
            return;
        };
        if self.settings.save.overwrite_dialog {
            self.show_save_dialog(format, Some(path));
            return;
        }
        if !self.editing.is_changed() && !self.editing.is_working() {
            self.show_toast(ctx, self.i18n.tr("save-no-change"));
            return;
        }
        let job = SaveJob {
            path,
            format,
            settings: self.settings.save.clone(),
        };
        if self.settings.save.confirm_overwrite {
            self.ask_overwrite(job, false);
        } else {
            self.start_save(ctx, job);
        }
    }

    fn ask_overwrite(&mut self, job: SaveJob, picked: bool) {
        let mut notes = self.save_notes();
        let modified = source::metadata(&job.path).ok().and_then(|m| m.modified);
        if !job.format.has_alpha() && self.image.as_ref().is_some_and(|img| img.has_alpha) {
            notes.push("save-note-alpha");
        }
        let known = self.editing.edit.as_ref().and_then(|e| e.doc.modified);
        if !picked && known.is_some() && modified != known {
            notes.push("save-note-changed");
        }
        let confirm = ConfirmSave {
            detail: crate::file_dialogs::describe(&job.path),
            path: job.path.clone(),
            notes,
            dont_ask: false,
            picked,
        };
        self.editing.confirm = Some((confirm, job));
    }

    /// 名前を付けて保存。
    fn show_save_as(&mut self) {
        let Some(img) = &self.image else { return };
        let last = self.settings.save.format;
        let format = Format::of(&img.path).or(last).unwrap_or(Format::Png);
        self.show_save_dialog(format, None);
    }

    fn show_save_dialog(&mut self, format: Format, overwrite: Option<PathBuf>) {
        if self.editing.choosing.is_some() {
            return;
        }
        self.editing.dialog = Some(SaveDialog {
            draft: self.settings.save.clone(),
            format,
            overwrite,
            has_alpha: self.image.as_ref().is_some_and(|img| img.has_alpha),
            notes: self.save_notes(),
        });
    }

    /// 保存する場所を、OS の画面で選ぶ。
    fn choose_place(&mut self, format: Format, settings: SaveSettings) {
        let Some(img) = &self.image else { return };
        // ファイルになっていない画像の名前には、拡張子が無い。
        let stem = match source::is_unsaved(&img.path) {
            true => img.path.file_name(),
            false => img.path.file_stem(),
        };
        let stem = stem.unwrap_or_default().to_string_lossy();
        let name = format!("{stem}.{}", format.extensions()[0]);
        let last = settings.folder.clone().filter(|_| settings.keep_folder);
        let own = || Some(source::folder(&img.path).to_path_buf());
        let usable = |d: &PathBuf| d.is_dir();
        let dir = last.filter(usable).or_else(own).filter(usable);
        if self.files.pick(Purpose::Save { name, format }, dir) {
            self.editing.choosing = Some((format, settings));
        } else {
            self.editing.after_save = None;
        }
    }

    /// 上書きしないことにしたので、同じフォルダーと名前から、保存する場所を選び直す。
    fn choose_again(&mut self, job: SaveJob) {
        let name = job.path.file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        let dir = job.path.parent().map(Path::to_path_buf);
        let format = job.format;
        if self.files.pick(Purpose::Save { name, format }, dir) {
            self.editing.choosing = Some((format, job.settings));
        } else {
            self.editing.after_save = None;
        }
    }

    /// 場所を選んだあとの上書きの確認を出していれば、閉じて選び直す。
    pub(super) fn decline_overwrite(&mut self) -> bool {
        match self.editing.confirm.take() {
            Some((confirm, job)) if confirm.picked => {
                self.choose_again(job);
                true
            }
            other => {
                self.editing.confirm = other;
                false
            }
        }
    }

    /// 保存する場所が決まった（やめたときは None）。
    pub(super) fn place_chosen(&mut self, ctx: &egui::Context, picked: Option<PathBuf>) {
        let Some((format, mut settings)) = self.editing.choosing.take() else {
            return;
        };
        let Some(chosen) = picked else {
            self.editing.after_save = None;
            return;
        };
        // 別の形式の拡張子を付けたら、その形式で保存する。知らないものなら、形式の拡張子を足す。
        let (path, format) = match Format::of(&chosen) {
            Some(typed) => (chosen.clone(), typed),
            None => (add_extension(&chosen, format), format),
        };
        settings.format = Some(format);
        settings.folder = path.parent().map(Path::to_path_buf);
        self.settings.save.format = settings.format;
        self.settings.save.folder = settings.folder.clone().filter(|_| settings.keep_folder);
        let job = SaveJob {
            path,
            format,
            settings,
        };
        // OS の画面が確かめていなければ、ここで確かめる。あるかどうか分からないときも、確かめる。
        let asked = pick::OS_CONFIRMS_OVERWRITE && job.path == chosen;
        if !asked && !matches!(job.path.try_exists(), Ok(false)) {
            self.ask_overwrite(job, true);
        } else {
            self.start_save(ctx, job);
        }
    }

    fn start_save(&mut self, ctx: &egui::Context, job: SaveJob) {
        if self.editing.saving.is_some() {
            return;
        }
        let Some(img) = &self.image else { return };
        let base = (img.path.clone(), img.version);
        let edit = self.editing.edit.as_ref();
        let edited = edit.map(|e| (e.doc.clone(), e.state().clone()));
        let state = edited.as_ref().map(|e| e.1.clone());
        let Some(opener) = self.opener(ctx) else {
            return;
        };
        let path = job.path.clone();
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let result = loader::catch_panic(|| Ok(write(job, edited, opener)));
            let _ = tx.send(result.unwrap_or_else(|e| Err(Failure::Other(e))));
            repaint.request_repaint();
        });
        self.editing.saving = Some(Saving {
            base,
            path,
            state,
            rx,
        });
    }

    fn poll_saving(&mut self, ctx: &egui::Context) {
        let Some(saving) = &self.editing.saving else {
            return;
        };
        let result = match saving.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Failure::Other("stopped".to_owned())),
        };
        let Some(saving) = self.editing.saving.take() else {
            return;
        };
        let next = self.editing.after_save.take();
        if let Err(failure) = result {
            // 閉じるのを待っていても、保存できなかったことが分かるよう、閉じない。
            self.editing.after_work = None;
            let text = failure_text(&self.i18n, &failure);
            self.show_toast(ctx, text);
            return;
        }
        self.saved(ctx, &saving);
        if let Some(next) = next {
            self.resume(ctx, next);
        }
    }

    /// 保存できたので、表示と覚えを合わせる。
    fn saved(&mut self, ctx: &egui::Context, saving: &Saving) {
        let path = &saving.path;
        self.cache.remove(path);
        self.pages.forget(path);
        self.thumbs.forget(path);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let text = self.i18n.tr_args("save-done", &[("name", &name)]);
        self.show_toast(ctx, text);
        // 保存している間に、別の画像に移っていた。
        let shown = self.image.as_ref().map(|img| img.path.clone());
        if shown.as_ref() != Some(&saving.base.0) || self.pending_path.is_some() {
            return;
        }
        let overwritten = shown.as_ref() == Some(path);
        // 同じフォルダーに保存したときと、名前の無い画像は、保存したファイルの表示に替える。
        // 別のフォルダーなら、今の場所のまま続けられるよう、表示は替えない。
        let unnamed = source::is_unsaved(&saving.base.0);
        let beside = !self.list.is_archive() && path.parent() == Some(self.list.dir.as_path());
        let switches = !overwritten && (unnamed || beside);
        let meta = source::metadata(path).ok();
        let (Some(state), Some(edit)) = (&saving.state, &mut self.editing.edit) else {
            // 変えていない画像を、そのまま保存した。
            if switches {
                let path = path.clone();
                self.open_path(ctx, &path);
            } else if overwritten {
                self.request_current(ctx);
            }
            return;
        };
        edit.set_saved(state);
        if !overwritten && !switches {
            return;
        }
        edit.set_file(meta.and_then(|m| m.modified));
        if let Some(img) = &mut self.image {
            img.path = path.clone();
            img.partner = None;
            img.modified = meta.and_then(|m| m.modified);
            img.file_size = meta.map_or(0, |m| m.len);
            if let Some(format) = Format::of(path) {
                img.format = format.label().to_uppercase();
            }
        }
        if let Some(scaled) = &mut self.scaled {
            scaled.key.path = path.clone();
        }
        self.scale_requested = None;
        if switches && let Ok(list) = FileList::open(path, &self.list_rules()) {
            self.remember_shown();
            self.set_list(list);
            self.visit = history::Visit::open(path);
            self.visit.show(path, false);
            self.prefetch_neighbors(ctx);
        }
    }

    /// 保存のダイアログを出す。
    pub(super) fn edit_windows(&mut self, ctx: &egui::Context) {
        if let Some((mut dialog, pending)) = self.editing.unsaved.take() {
            match dialog.show(ctx, &self.i18n) {
                UnsavedOutcome::Open => self.editing.unsaved = Some((dialog, pending)),
                UnsavedOutcome::Cancel => {}
                UnsavedOutcome::Discard => {
                    self.settings.save.confirm_unsaved &= !dialog.dont_ask;
                    self.discard(ctx, pending);
                }
                UnsavedOutcome::Save => {
                    self.editing.after_save = Some(pending);
                    match dialog.overwrite {
                        Some(path) if !self.settings.save.overwrite_dialog => {
                            if let Some(format) = Format::of(&path) {
                                let settings = self.settings.save.clone();
                                let job = SaveJob {
                                    path,
                                    format,
                                    settings,
                                };
                                self.start_save(ctx, job);
                            }
                        }
                        _ => self.save(ctx),
                    }
                }
            }
            return;
        }
        if let Some((mut confirm, job)) = self.editing.confirm.take() {
            match confirm.show(ctx, &self.i18n) {
                Outcome::Open => self.editing.confirm = Some((confirm, job)),
                Outcome::Close if confirm.picked => self.choose_again(job),
                Outcome::Close => self.editing.after_save = None,
                Outcome::Go => {
                    self.settings.save.confirm_overwrite &= !confirm.dont_ask;
                    self.start_save(ctx, job);
                }
            }
            return;
        }
        if let Some(mut dialog) = self.editing.dialog.take() {
            match dialog.show(ctx, &self.i18n) {
                Outcome::Open => self.editing.dialog = Some(dialog),
                Outcome::Close => self.editing.after_save = None,
                Outcome::Go => {
                    self.settings.save = dialog.draft.clone();
                    match dialog.overwrite {
                        Some(path) => self.start_save(
                            ctx,
                            SaveJob {
                                path,
                                format: dialog.format,
                                settings: dialog.draft,
                            },
                        ),
                        None => self.choose_place(dialog.format, dialog.draft),
                    }
                }
            }
        }
    }

    /// いちばん手前の、保存のダイアログを閉じる。無ければ false。
    pub(super) fn close_edit_dialog(&mut self) -> bool {
        let editing = &mut self.editing;
        let closed = editing.unsaved.take().is_some()
            || editing.confirm.take().is_some()
            || editing.dialog.take().is_some();
        if closed {
            editing.after_save = None;
        }
        closed
    }
}

/// 保存する（別のスレッドで呼ぶ）。
fn write(
    job: SaveJob,
    edited: Option<(Arc<Document>, State)>,
    opener: Opener,
) -> Result<(), Failure> {
    let (doc, state) = match edited {
        Some(edited) => edited,
        None => opener
            .open()
            .map(|(doc, state)| (Arc::new(doc), state))
            .map_err(Failure::Other)?,
    };
    let s = &job.settings;
    let content = Content {
        image: &state.image,
        profile: doc.profile.as_ref(),
        dpi: state.dpi,
        metadata: s.keep_metadata.then_some(&doc.metadata),
    };
    let data = save::encode(&content, job.format, s)?;
    save::write(&job.path, &data, doc.modified.filter(|_| s.keep_time))
}

/// 名前の後ろに、形式の拡張子を足す。
fn add_extension(path: &Path, format: Format) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(format.extensions()[0]);
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_added() {
        let add = |name: &str| add_extension(Path::new(name), Format::Jpeg);
        assert_eq!(add("/a/x"), Path::new("/a/x.jpg"));
        assert_eq!(add("/a/x.1"), Path::new("/a/x.1.jpg"));
    }
}
