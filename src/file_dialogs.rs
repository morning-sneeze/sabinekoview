//! ファイル操作のダイアログ：名前の変更、移動・コピー、削除と上書きの確認（シート No.37〜No.40）。

use std::path::{Path, PathBuf};

use egui::text::{CCursor, CCursorRange};
use egui::{Event, Key, Modifiers, MouseWheelUnit, vec2};

use crate::command::Transfer;
use crate::dialog;
use crate::drop_zone::{self, State};
use crate::file_ops::{self, BadName, Failure, Job, Kind};
use crate::help::Topic;
use crate::i18n::I18n;
use crate::settings::{REGISTERED_FOLDERS, TransferSettings};
use crate::settings_dialog::same_name_box;
use crate::source;
use crate::theme;

const NAME_WIDTH: f32 = 280.0;
const EXTENSION_WIDTH: f32 = 64.0;
const FOLDER_WIDTH: f32 = 360.0;
/// 確認の文の幅。長い名前は、ここで折り返す。
const CONFIRM_WIDTH: f32 = 400.0;
const SPACING: f32 = 8.0;

/// 入力欄に入力を向け、中身をすべて選ぶ。
pub fn focus_all(ctx: &egui::Context, id: egui::Id, text: &str) {
    ctx.memory_mut(|m| m.request_focus(id));
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let end = CCursor::new(text.chars().count());
    let all = CCursorRange::two(CCursor::new(0), end);
    state.cursor.set_char_range(Some(all));
    state.store(ctx, id);
}

pub fn take_enter(ctx: &egui::Context) -> bool {
    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
}

pub fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// 失敗した理由の文章。
pub fn failure_text(i18n: &I18n, failure: &Failure) -> String {
    match failure {
        Failure::Exists(path) => i18n.tr_args("files-error-exists", &[("name", &name_of(path))]),
        Failure::NoTrash => i18n.tr("files-error-no-trash"),
        Failure::SameFile => i18n.tr("files-error-same"),
        Failure::NoFolder => i18n.tr("files-error-no-folder"),
        Failure::Canceled => i18n.tr("files-canceled"),
        Failure::Other(reason) => i18n.tr_args("files-error", &[("reason", reason)]),
    }
}

/// 名前の変更。拡張子は別の欄で直す。
pub struct RenameDialog {
    pub path: PathBuf,
    stem: String,
    extension: String,
    opened: bool,
    pub error: Option<String>,
}

pub enum RenameOutcome {
    Open,
    Close,
    /// この名前にする。
    Rename(String),
}

impl RenameDialog {
    pub fn new(path: PathBuf) -> Self {
        let text = |s: Option<&std::ffi::OsStr>| s.unwrap_or_default().to_string_lossy().into();
        Self {
            stem: text(path.file_stem()),
            extension: text(path.extension()),
            path,
            opened: true,
            error: None,
        }
    }

    fn name(&self) -> String {
        match self.extension.trim() {
            "" => self.stem.clone(),
            ext => format!("{}.{ext}", self.stem),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n) -> RenameOutcome {
        let t = |k: &str| i18n.tr(k);
        let mut ok = false;
        let mut cancel = false;
        let open = dialog::show(ctx, i18n, t("rename-title"), None, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(t("rename-name"));
                    let edit = egui::TextEdit::singleline(&mut self.stem);
                    let r = ui.add(edit.desired_width(NAME_WIDTH));
                    if std::mem::take(&mut self.opened) {
                        focus_all(ctx, r.id, &self.stem);
                    }
                });
                ui.vertical(|ui| {
                    ui.label(t("rename-extension"));
                    let edit = egui::TextEdit::singleline(&mut self.extension);
                    ui.add(edit.desired_width(EXTENSION_WIDTH));
                });
            });
            if let Some(error) = &self.error {
                theme::warn_label(ui, error);
            }
            ui.add_space(SPACING);
            dialog::footer(ui, |ui| {
                ok = dialog::button(ui, true, &t("button-ok"), "Enter").clicked();
                cancel = dialog::button(ui, true, &t("button-cancel"), "Esc").clicked();
            });
        });
        ok |= take_enter(ctx);
        if cancel || !open {
            return RenameOutcome::Close;
        }
        if !ok {
            return RenameOutcome::Open;
        }
        let name = self.name();
        if name == name_of(&self.path) {
            return RenameOutcome::Close; // 変えていない。
        }
        match file_ops::check_name(&name, cfg!(windows)) {
            Ok(()) => return RenameOutcome::Rename(name),
            Err(e) => {
                self.error = Some(t(match e {
                    BadName::Empty => "rename-error-empty",
                    BadName::Character if cfg!(windows) => "rename-error-character-windows",
                    BadName::Character => "rename-error-character",
                    BadName::Reserved => "rename-error-reserved",
                }));
            }
        }
        RenameOutcome::Open
    }
}

/// 移動・コピー。
pub struct TransferDialog {
    pub kind: Transfer,
    pub path: PathBuf,
    /// 相対パスの基点（ファイルか、書庫のあるフォルダー）。
    pub base: PathBuf,
    /// 画面で直している設定。閉じるときに、本物に移す。
    pub draft: TransferSettings,
    /// 入力を向けている欄（登録フォルダーの一覧で使う）。
    slot: usize,
    /// 次の描画で、`slot` の欄に入力を向ける。
    refocus: bool,
    /// 操作が終わるのを待っている。
    pub busy: bool,
    pub error: Option<String>,
    /// まだ1段に足りないホイールの量。
    wheel: f32,
}

pub enum TransferOutcome {
    Open,
    Close,
    /// このフォルダーへ行う。
    Go(PathBuf),
    /// フォルダーを選ぶ画面を出す（選んだら `set_folder` に渡す）。
    Browse(Option<PathBuf>),
}

impl TransferDialog {
    pub fn new(kind: Transfer, path: PathBuf, settings: &TransferSettings) -> Self {
        let mut draft = settings.clone();
        draft.registered.resize(REGISTERED_FOLDERS, String::new());
        Self {
            kind,
            base: source::folder(&path).to_path_buf(),
            path,
            draft,
            slot: 0,
            refocus: true,
            busy: false,
            error: None,
            wheel: 0.0,
        }
    }

    /// 入力を向けている欄の中身。
    fn text(&mut self) -> &mut String {
        if self.draft.use_registered {
            &mut self.draft.registered[self.slot]
        } else {
            &mut self.draft.folder
        }
    }

    /// 選んだフォルダーや、ドロップされたフォルダーを、今の欄に入れる。
    pub fn set_folder(&mut self, dir: &Path) {
        *self.text() = dir.display().to_string();
        self.refocus = true;
        self.error = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n) -> TransferOutcome {
        let t = |k: &str| i18n.tr(k);
        let (title, act) = match self.kind {
            Transfer::Move => ("transfer-title-move", "transfer-move"),
            Transfer::Copy => ("transfer-title-copy", "transfer-copy"),
        };
        if self.draft.use_registered {
            self.follow_wheel(ctx);
        }
        let mut go = false;
        let mut browse = false;
        let mut close = false;
        let enabled = !self.busy;
        let open = dialog::show(ctx, i18n, t(title), Some(Topic::Transfer), |ui| {
            let name = name_of(&self.path);
            ui.add(egui::Label::new(egui::RichText::new(&name).strong()).truncate())
                .on_hover_text(&name);
            ui.add_space(SPACING / 2.0);
            let count = if self.draft.use_registered {
                REGISTERED_FOLDERS
            } else {
                ui.label(t("transfer-folder"));
                1
            };
            let refocus = std::mem::take(&mut self.refocus);
            for i in 0..count {
                ui.horizontal(|ui| {
                    let registered = self.draft.use_registered;
                    let text = if registered {
                        &mut self.draft.registered[i]
                    } else {
                        &mut self.draft.folder
                    };
                    if registered {
                        let number = egui::Button::new(format!("{}", i + 1));
                        let number = number.min_size(vec2(32.0, 0.0));
                        let usable = enabled && !text.trim().is_empty();
                        if ui
                            .add_enabled(usable, number)
                            .on_hover_text(t(act))
                            .clicked()
                        {
                            self.slot = i;
                            go = true;
                        }
                    }
                    let edit = egui::TextEdit::singleline(text)
                        .id_salt(("folder", i))
                        .desired_width(FOLDER_WIDTH);
                    let r = ui.add_enabled(enabled, edit);
                    if refocus && (i == self.slot || !registered) {
                        focus_all(ctx, r.id, text);
                    }
                    if r.has_focus() && registered {
                        self.slot = i;
                    }
                    let button = egui::Button::new(t("transfer-browse"));
                    if ui.add_enabled(enabled, button).clicked() {
                        self.slot = if registered { i } else { self.slot };
                        browse = true;
                    }
                });
            }
            // どのファイルも、そのフォルダーを行き先として受け取れる。
            let hovered = drop_zone::hovered(ctx).filter(|_| enabled);
            let state = State::of(hovered.as_deref(), |_| true);
            let slot = (self.slot + 1).to_string();
            let text = if self.draft.use_registered {
                i18n.tr_args("transfer-drop-slot", &[("slot", &slot)])
            } else {
                t("transfer-drop")
            };
            ui.add_enabled_ui(enabled, |ui| {
                drop_zone::zone(ui, FOLDER_WIDTH, state, text);
            });
            ui.small(t("transfer-note"));
            ui.add_space(SPACING);
            ui.horizontal(|ui| {
                ui.label(t("transfer-same-name"));
                same_name_box(ui, i18n, "same-name", &mut self.draft.same_name);
            });
            let registered = &mut self.draft.use_registered;
            if ui
                .checkbox(registered, t("transfer-use-registered"))
                .changed()
            {
                self.refocus = true;
                self.error = None;
            }
            if let Some(error) = &self.error {
                ui.set_max_width(ui.min_rect().width());
                theme::warn_label(ui, error);
            }
            ui.add_space(SPACING);
            dialog::footer(ui, |ui| {
                // 出たり消えたりしてもボタンが動かないよう、左に置く。
                if self.busy {
                    ui.spinner();
                }
                if self.draft.use_registered {
                    close = dialog::button(ui, true, &t("button-close"), "Esc").clicked();
                } else {
                    go = dialog::button(ui, enabled, &t(act), "Enter").clicked();
                    close = dialog::button(ui, true, &t("button-cancel"), "Esc").clicked();
                }
            });
        });
        go |= take_enter(ctx) && enabled;
        if close || !open {
            return TransferOutcome::Close;
        }
        let base = self.base.clone();
        let dir = file_ops::resolve_dir(self.text(), &base);
        if browse {
            return TransferOutcome::Browse(dir.filter(|d| d.is_dir()));
        }
        match dir {
            Some(dir) if go => TransferOutcome::Go(dir),
            None if go => {
                self.error = Some(t("transfer-error-empty"));
                TransferOutcome::Open
            }
            _ => TransferOutcome::Open,
        }
    }

    /// ホイールで、入力を向ける欄を上下に移す（MassiGra と同じ）。
    fn follow_wheel(&mut self, ctx: &egui::Context) {
        let turned: f32 = ctx.input(|i| {
            let events = i.events.iter().filter_map(|e| match e {
                Event::MouseWheel { unit, delta, .. } => Some(match unit {
                    MouseWheelUnit::Point => delta.y / 40.0,
                    _ => delta.y,
                }),
                _ => None,
            });
            events.sum()
        });
        self.wheel += turned;
        let steps = self.wheel.trunc();
        if steps != 0.0 {
            self.wheel -= steps;
            let slot = self.slot as isize - steps as isize;
            self.slot = slot.clamp(0, REGISTERED_FOLDERS as isize - 1) as usize;
            self.refocus = true;
        }
    }
}

/// 元に戻せない操作の前の確認。
pub enum Confirm {
    Delete {
        job: Job,
        /// 次からは確かめずにごみ箱へ入れる。
        dont_ask: bool,
        /// ごみ箱に入れようとしたが、使えない場所だった。
        no_trash: bool,
        /// 選んであるボタン（完全に消すときだけ使う）。
        chosen: usize,
    },
    /// 行き先に、同じ名前のファイルがある。
    Overwrite {
        job: Job,
        /// 今のファイルと、上書きされるファイルの、大きさと日時。
        details: [String; 2],
        /// 名前を変えるときの、新しい名前。
        new_name: String,
        /// 選んであるボタン。
        chosen: usize,
    },
}

#[derive(Clone, Copy)]
pub enum ConfirmOutcome {
    Open,
    Close,
    Go,
    /// 名前を変えて、両方を残す。
    Rename,
}

impl Confirm {
    pub fn delete(job: Job) -> Self {
        Confirm::Delete {
            job,
            dont_ask: false,
            no_trash: false,
            // うっかり Enter を押しても消えないよう、はじめは「キャンセル」を選んでおく。
            chosen: 1,
        }
    }

    /// ごみ箱が使えない場所なので、完全に消してよいか。
    pub fn delete_without_trash(job: Job) -> Self {
        let kind = Kind::Delete;
        Confirm::Delete {
            job: Job { kind, ..job },
            dont_ask: false,
            no_trash: true,
            // うっかり Enter を押しても消えないよう、はじめは「キャンセル」を選んでおく。
            chosen: 1,
        }
    }

    pub fn overwrite(job: Job, target: &Path) -> Self {
        let details = [describe(&job.path), describe(target)];
        Confirm::Overwrite {
            job,
            details,
            new_name: name_of(&file_ops::numbered(target)),
            chosen: 0,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n) -> ConfirmOutcome {
        let t = |k: &str| i18n.tr(k);
        let (title, job) = match &*self {
            Confirm::Delete { job, .. } => ("confirm-delete-title", job),
            Confirm::Overwrite { job, .. } => ("confirm-overwrite-title", job),
        };
        let args = [("name", name_of(&job.path)), ("folder", name_of(&job.dir))];
        let args = args.each_ref().map(|(k, v)| (*k, v.as_str()));
        let kind = job.kind;
        // 下に並べるボタンと、押した結果。
        let cancel = ("button-cancel", ConfirmOutcome::Close);
        let buttons = match (&*self, kind) {
            (Confirm::Delete { .. }, _) => vec![("confirm-delete", ConfirmOutcome::Go), cancel],
            (Confirm::Overwrite { .. }, kind) => {
                let rename = match kind {
                    Kind::Move => "confirm-rename-move",
                    _ => "confirm-rename-copy",
                };
                let overwrite = ("confirm-overwrite", ConfirmOutcome::Go);
                vec![overwrite, (rename, ConfirmOutcome::Rename), cancel]
            }
        };
        // Tab と矢印でボタンを選べるか。ごみ箱に入れる確認には、チェックの欄もあるので使わない。
        let choosing = kind != Kind::Trash;
        let mut chosen = match self {
            _ if !choosing => 0,
            Confirm::Delete { chosen, .. } | Confirm::Overwrite { chosen, .. } => *chosen,
        };
        if choosing {
            let count = buttons.len();
            let take = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
            // Shift なしの組み合わせは Shift ありにも合うので、Shift+Tab を先に見る。
            if take(Modifiers::SHIFT, Key::Tab) || take(Modifiers::NONE, Key::ArrowLeft) {
                chosen = (chosen + count - 1) % count;
            }
            if take(Modifiers::NONE, Key::Tab) || take(Modifiers::NONE, Key::ArrowRight) {
                chosen = (chosen + 1) % count;
            }
        }
        let mut clicked = None;
        // チェックの欄をキーで選んでいるときの Enter は、チェックの切り替えに使う。
        let mut enter_checks = false;
        let open = dialog::show(ctx, i18n, t(title), None, |ui| {
            ui.set_max_width(CONFIRM_WIDTH);
            match self {
                Confirm::Delete { dont_ask, .. } if !choosing => {
                    ui.label(i18n.tr_args("confirm-trash-text", &args));
                    ui.add_space(SPACING / 2.0);
                    let check = ui.checkbox(dont_ask, t("confirm-dont-ask"));
                    let check = check.on_hover_text(t("confirm-dont-ask-tip"));
                    enter_checks = check.has_focus();
                }
                Confirm::Delete { no_trash, .. } => {
                    ui.label(i18n.tr_args("confirm-delete-text", &args));
                    let note = if *no_trash {
                        "confirm-delete-no-trash"
                    } else {
                        "confirm-delete-note"
                    };
                    theme::warn_label(ui, t(note));
                }
                Confirm::Overwrite {
                    details, new_name, ..
                } => {
                    ui.label(i18n.tr_args("confirm-overwrite-text", &args));
                    ui.add_space(SPACING / 2.0);
                    let labels = ["confirm-overwrite-new", "confirm-overwrite-old"];
                    egui::Grid::new("overwrite").show(ui, |ui| {
                        for (label, detail) in labels.iter().zip(details) {
                            ui.label(t(label));
                            ui.label(&*detail);
                            ui.end_row();
                        }
                        ui.label(t("confirm-overwrite-renamed"));
                        ui.add(egui::Label::new(&*new_name).wrap());
                        ui.end_row();
                    });
                }
            }
            ui.add_space(SPACING);
            dialog::footer(ui, |ui| {
                for (i, (text, _)) in buttons.iter().enumerate() {
                    let key = match (i == chosen, i + 1 == buttons.len()) {
                        (true, true) => "Enter / Esc",
                        (true, false) => "Enter",
                        (false, true) => "Esc",
                        (false, false) => "",
                    };
                    let button = dialog::button(ui, true, &t(text), key);
                    if button.clicked() {
                        clicked = Some(i);
                    }
                    if choosing && i == chosen {
                        show_chosen(ui, &button);
                    }
                }
            });
        });
        if !enter_checks && take_enter(ctx) {
            // 選んであるボタンを押したことにする。
            clicked = clicked.or(Some(chosen));
        }
        if choosing {
            match self {
                Confirm::Delete { chosen: c, .. } | Confirm::Overwrite { chosen: c, .. } => {
                    *c = chosen;
                }
            }
        }
        match clicked {
            _ if !open => ConfirmOutcome::Close,
            Some(i) => buttons[i].1,
            None => ConfirmOutcome::Open,
        }
    }
}

/// 選んであるボタンに入力を向け、枠を付ける。
fn show_chosen(ui: &egui::Ui, button: &egui::Response) {
    // Tab と矢印は `Confirm::show` で見るので、egui には選ぶものを動かさせない。
    let filter = egui::EventFilter {
        tab: true,
        horizontal_arrows: true,
        vertical_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|m| {
        m.request_focus(button.id);
        m.set_focus_lock_filter(button.id, filter);
    });
    let stroke = egui::Stroke::new(2.0, theme::palette().accent);
    let radius = ui.visuals().widgets.inactive.corner_radius + 1;
    ui.painter().rect_stroke(
        button.rect.expand(1.0),
        radius,
        stroke,
        egui::StrokeKind::Outside,
    );
}

/// ファイルの大きさと更新日時。
pub fn describe(path: &Path) -> String {
    let Ok(meta) = source::metadata(path) else {
        return String::new();
    };
    let time = meta.modified.and_then(crate::app::local_time);
    let size = crate::app::human_size(meta.len);
    format!("{size}  {}", time.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_and_the_extension_are_joined() {
        let mut d = RenameDialog::new(PathBuf::from("/a/x.y.png"));
        assert_eq!((d.stem.as_str(), d.extension.as_str()), ("x.y", "png"));
        assert_eq!(d.name(), "x.y.png");
        d.extension = " ".into();
        assert_eq!(d.name(), "x.y");
        assert_eq!(RenameDialog::new(PathBuf::from("/a/x")).name(), "x");
    }

    #[test]
    fn folders_go_to_the_chosen_field() {
        let settings = TransferSettings::default();
        let mut d = TransferDialog::new(Transfer::Move, "/a/x.png".into(), &settings);
        d.set_folder(Path::new("/b"));
        d.draft.use_registered = true;
        d.slot = 9;
        d.set_folder(Path::new("/c"));
        assert_eq!(d.draft.folder, "/b");
        assert_eq!(d.draft.registered(9), "/c");
        assert_eq!(d.draft.registered(0), "");
    }
}
