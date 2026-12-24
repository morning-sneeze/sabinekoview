//! 設定としおりの書き出しと読み込み（設定の画面の「書き出しと読み込み」）。

use super::*;
use crate::pick::Purpose;
use crate::settings_dialog::TransferRequest;
use crate::settings_transfer::{self, Failure};

/// 注意の文の幅。長い文は、ここで折り返す。
const CHOICE_WIDTH: f32 = 380.0;

/// しおりを含めるかを選ぶダイアログ。
pub(super) struct BookmarksChoice {
    /// 読み込むファイル。書き出すときは None。
    import: Option<PathBuf>,
    /// 含められるしおりの数。
    count: usize,
    include: bool,
}

impl BookmarksChoice {
    fn new(import: Option<PathBuf>, count: usize) -> Self {
        Self {
            import,
            count,
            include: true,
        }
    }

    /// 決めたら Some(true)、やめたら Some(false)。
    fn show(&mut self, ctx: &egui::Context, i18n: &I18n) -> Option<bool> {
        let t = |k: &str| i18n.tr(k);
        let count = self.count.to_string();
        let (title, check, note, go) = match self.import {
            None => (
                "settings-export-title",
                "settings-export-bookmarks",
                "settings-export-bookmarks-note",
                "settings-export-choose",
            ),
            Some(_) => (
                "settings-import-title",
                "settings-import-bookmarks",
                "settings-import-bookmarks-note",
                "settings-import",
            ),
        };
        let (mut ok, mut cancel) = (false, false);
        // 閉じるまでは設定の画面を触れないように、間に透明な板を置く。並びは、出した順になる。
        let screen = ctx.content_rect();
        let cover = egui::Area::new(egui::Id::unique("bookmarks-choice-cover"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.allocate_response(screen.size(), egui::Sense::click_and_drag());
            });
        ctx.move_to_top(cover.response.layer_id);
        let open = dialog::show(ctx, i18n, t(title), None, |ui| {
            let layer = ui.layer_id();
            ctx.move_to_top(layer);
            ctx.memory_mut(|m| m.set_modal_layer(layer));
            ui.set_max_width(CHOICE_WIDTH);
            let text = i18n.tr_args(check, &[("count", &count)]);
            ui.checkbox(&mut self.include, text);
            ui.indent("bookmarks-note", |ui| ui.label(t(note)));
            ui.add_space(DIALOG_BOTTOM);
            dialog::footer(ui, |ui| {
                ok = dialog::button(ui, true, &t(go), "Enter").clicked();
                cancel = dialog::button(ui, true, &t("button-cancel"), "Esc").clicked();
            });
        });
        ok |= crate::file_dialogs::take_enter(ctx);
        match (cancel || !open, ok) {
            (true, _) => Some(false),
            (_, true) => Some(true),
            _ => None,
        }
    }
}

impl SabiApp {
    pub(super) fn transfer_settings(&mut self, ctx: &egui::Context, request: TransferRequest) {
        match request {
            TransferRequest::Export => match self.bookmarks.latest() {
                // しおりが無ければ、選ぶことも無い。
                Ok(items) if items.is_empty() => {
                    let purpose = Purpose::ExportSettings { bookmarks: false };
                    self.files.pick(purpose, None);
                }
                Ok(items) => {
                    self.bookmarks_choice = Some(BookmarksChoice::new(None, items.len()));
                }
                Err(e) => {
                    let e = self.export_error(&self.bookmark_read_error(&e));
                    self.report_transfer(ctx, Err(e));
                }
            },
            TransferRequest::Import => {
                self.files.pick(Purpose::ImportSettings, None);
            }
        }
    }

    pub(super) fn bookmarks_choice_window(&mut self, ctx: &egui::Context) {
        let Some(choice) = &mut self.bookmarks_choice else {
            return;
        };
        let Some(go) = choice.show(ctx, &self.i18n) else {
            return;
        };
        let Some(choice) = self.bookmarks_choice.take().filter(|_| go) else {
            return;
        };
        let bookmarks = choice.include;
        match choice.import {
            Some(path) => self.import_settings(ctx, &path, bookmarks),
            None => {
                self.files.pick(Purpose::ExportSettings { bookmarks }, None);
            }
        }
    }

    /// 選んだファイルにしおりが入っていれば、それも読み込むかを先に選んでもらう。
    pub(super) fn ask_import(&mut self, ctx: &egui::Context, path: PathBuf) {
        match settings_transfer::read(&path, &self.settings) {
            Ok(new) if !new.bookmarks.is_empty() => {
                let count = new.bookmarks.len();
                self.bookmarks_choice = Some(BookmarksChoice::new(Some(path), count));
            }
            // 読めないときも、理由はそこで知らせる。
            _ => self.import_settings(ctx, &path, false),
        }
    }

    pub(super) fn export_settings(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        with_bookmarks: bool,
    ) {
        let bookmarks = match with_bookmarks {
            true => self.bookmarks.latest(),
            false => Ok(Vec::new()),
        };
        let result = bookmarks
            .map_err(|e| self.bookmark_read_error(&e))
            .and_then(|bookmarks| settings_transfer::export(&self.settings, &bookmarks))
            .and_then(|text| settings::replace_file(path, &text).map_err(|e| e.to_string()));
        let result = match result {
            Ok(()) => Ok(self.i18n.tr("settings-exported")),
            Err(e) => Err(self.export_error(&e)),
        };
        self.report_transfer(ctx, result);
    }

    fn export_error(&self, reason: &str) -> String {
        self.i18n
            .tr_args("settings-export-error", &[("reason", reason)])
    }

    /// 読み込んだ設定を、設定の画面に入れる。「適用」か「OK」までは、何も変えず、保存もしない。
    fn import_settings(&mut self, ctx: &egui::Context, path: &Path, with_bookmarks: bool) {
        match settings_transfer::read(path, &self.settings) {
            Ok(new) => {
                let bookmarks = match with_bookmarks {
                    true => new.bookmarks,
                    false => Vec::new(),
                };
                let dialog = self
                    .settings_dialog
                    .get_or_insert_with(|| SettingsDialog::new(&self.settings, ctx));
                dialog.import(new.settings, bookmarks, ctx);
                dialog.show_transfer_result(Ok(self.i18n.tr("settings-imported")));
            }
            Err(e) => self.report_transfer(ctx, Err(self.import_error(e))),
        }
    }

    /// 設定の画面で決まった、読み込んだ設定を使い始める。できなければ、何も変えずに false。
    pub(super) fn apply_import(&mut self, ctx: &egui::Context) -> bool {
        let Some(dialog) = &mut self.settings_dialog else {
            return false;
        };
        let Some((settings, bookmarks)) = dialog.imported() else {
            return false;
        };
        let bookmarks = bookmarks.to_vec();
        let mut new = match settings_transfer::keep_local(settings, &self.settings) {
            Ok(new) => new,
            Err(e) => {
                let error = self.import_error(e);
                self.show_import_error(error);
                return false;
            }
        };
        // 今のしおりは残して、無いものだけを足す。
        let mut added = 0;
        if !bookmarks.is_empty() {
            let result = match self.bookmarks.latest() {
                Ok(old) => {
                    added = bookmarks::absent(&old, &bookmarks).len();
                    let result = self.bookmarks.append(&bookmarks);
                    result.map_err(|e| self.bookmark_error(&e))
                }
                Err(e) => Err(self.bookmark_read_error(&e)),
            };
            if let Err(error) = result {
                self.show_import_error(self.import_error(Failure::Other(error)));
                return false;
            }
        }
        if let Some(dialog) = &mut self.settings_dialog {
            dialog.apply_to(&mut new);
            dialog.finish_import();
        }
        self.adopt_settings(ctx, new);
        let mut text = self.i18n.tr("settings-import-applied");
        if added > 0 {
            let args = [("count", &*added.to_string())];
            text.push_str(&self.i18n.tr_args("settings-imported-bookmarks", &args));
        }
        if let Some(dialog) = &mut self.settings_dialog {
            dialog.show_transfer_result(Ok(text));
        }
        true
    }

    fn show_import_error(&mut self, error: String) {
        if let Some(dialog) = &mut self.settings_dialog {
            dialog.show_import_error(error);
        }
    }

    fn bookmark_read_error(&self, e: &std::io::Error) -> String {
        let args = [("reason", &*e.to_string())];
        self.i18n.tr_args("bookmark-read-error", &args)
    }

    pub(super) fn bookmark_error(&self, e: &std::io::Error) -> String {
        let args = [("reason", &*e.to_string())];
        self.i18n.tr_args("bookmark-error", &args)
    }

    fn import_error(&self, e: Failure) -> String {
        match e {
            Failure::NotSettings => self.i18n.tr("settings-import-not-settings"),
            Failure::Other(e) => self
                .i18n
                .tr_args("settings-import-error", &[("reason", &e)]),
        }
    }

    /// 結果を設定の画面に出す。閉じていれば、画像の上に知らせる。
    fn report_transfer(&mut self, ctx: &egui::Context, result: Result<String, String>) {
        match &mut self.settings_dialog {
            Some(dialog) => dialog.show_transfer_result(result),
            None => {
                let (Ok(text) | Err(text)) = result;
                self.show_toast(ctx, text);
            }
        }
    }

    /// 設定をまるごと入れ替えて、すぐに使い始める。
    fn adopt_settings(&mut self, ctx: &egui::Context, new: Settings) {
        let old = std::mem::replace(&mut self.settings, new);
        let s = &self.settings;
        self.keymap = Keymap::new(&s.input.keys);
        self.mouse_map = MouseMap::new(&s.input.mouse);
        let (language, theme) = (s.language, s.theme);
        let level = match s.always_on_top {
            true => egui::WindowLevel::AlwaysOnTop,
            false => egui::WindowLevel::Normal,
        };
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
        ctx.send_viewport_cmd(ViewportCommand::Decorations(s.show_caption));
        let new_font = s.font_file != old.font_file || s.font_family != old.font_family;
        self.apply(ctx, Action::SetLanguage(language));
        self.apply(ctx, Action::SetTheme(theme));
        if new_font {
            self.reload_fonts(ctx);
        }
        // 開いたままだと、前の割り当てを「適用」で書き戻してしまう。
        self.input_dialog = None;
        self.forget_explorer();
        self.forget_renamed();
        self.view.reset();
        self.want_window_fit = true;
        self.reload_current(ctx);
    }
}
