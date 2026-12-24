//! 「他のアプリの設定」のダイアログ（シート No.113）。

use std::path::{Path, PathBuf};

use egui::{Vec2, vec2};

use crate::apps::{self, APPS, App, Send, WindowState};
use crate::archive::is_archive_path;
use crate::dialog;
use crate::draft::Draft;
use crate::drop_zone::{self, State};
use crate::file_list::is_image_path;
use crate::help::Topic;
use crate::i18n::I18n;
use crate::settings_dialog::{
    Outcome, buttons_with_left, keep_tab_width, page_spacing, row, tabbed, with_hint,
};

const CONTENT_SIZE: Vec2 = vec2(500.0, 360.0);
const FIELD_WIDTH: f32 = 240.0;
/// 名前の長さの上限と、左の一覧に出す長さ（文字数。MassiGra の上限と同じ）。
const NAME_CHARS: usize = 50;
const LIST_CHARS: usize = 14;

pub struct AppsDialog {
    draft: Draft<[App; APPS]>,
    selected: usize,
    pub browse: bool,
}

impl AppsDialog {
    pub fn new(saved: &[App], i18n: &I18n) -> Self {
        Self {
            draft: Draft::new(apps::all(saved, i18n)),
            selected: 0,
            browse: false,
        }
    }

    pub fn apps(&self) -> &[App; APPS] {
        &self.draft.value
    }

    /// ドロップされたものを、実行ファイルとして受け取れるか。
    pub fn accepts(path: &Path) -> bool {
        path.is_file() && !is_image_path(path) && !is_archive_path(path)
    }

    /// 選んだ実行ファイルや、ドロップされた実行ファイルを入れる。
    pub fn set_program(&mut self, path: &Path) {
        let app = &mut self.draft.value[self.selected];
        app.command = path.display().to_string();
        app.name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .take(NAME_CHARS)
            .collect();
    }

    /// 今の実行ファイルのフォルダー（「参照」で最初に見せる）。
    pub fn folder(&self) -> Option<PathBuf> {
        let command = Path::new(self.draft.value[self.selected].command.trim_matches('"'));
        let dir = command.parent().filter(|d| d.is_absolute() && d.is_dir());
        dir.map(Path::to_path_buf)
    }

    /// 画面を出す。`saved` は今の設定。
    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n, saved: &[App]) -> Outcome {
        self.draft.follow(&apps::all(saved, i18n));
        let mut outcome = Outcome::default();
        let open = dialog::show_tabbed(ctx, i18n, i18n.tr("apps-title"), Topic::Apps, |ui| {
            let tabs: Vec<_> = self.draft.value.iter().enumerate().map(list_item).collect();
            let initial = apps::all(&[], i18n);
            let initial = initial.iter().enumerate().map(|app| list_item(app).1);
            keep_tab_width(ui, initial.collect());
            let mut selected = self.selected;
            let clicked = tabbed(ui, &tabs, &mut selected, CONTENT_SIZE, |ui, i, _| {
                self.fields(ui, i18n, i);
            });
            // クリックでなければ、順番を入れ替えて選ぶものが動いたのかもしれない。
            if clicked {
                self.selected = selected;
            }
            dialog::footer_line(ui, crate::app::DIALOG_TABBED_BOTTOM);
            let reset;
            (reset, outcome) = buttons_with_left(ui, i18n, self.draft.is_changed(), |ui| {
                dialog::button(ui, true, &i18n.tr("apps-reset"), "")
                    .on_hover_text(i18n.tr("apps-reset-note"))
                    .clicked()
            });
            if reset {
                self.draft.value = apps::all(&[], i18n);
            }
        });
        outcome.close |= !open;
        outcome
    }

    fn fields(&mut self, ui: &mut egui::Ui, i18n: &I18n, i: usize) {
        let t = |k: &str| i18n.tr(k);
        page_spacing(ui);
        let app = &mut self.draft.value[i];
        let text = |ui: &mut egui::Ui, value: &mut String, max: usize| {
            let edit = egui::TextEdit::singleline(value).char_limit(max);
            ui.add(edit.desired_width(FIELD_WIDTH));
        };
        with_hint(ui, &t("apps-name-note"), |ui| {
            row(ui, &t("apps-name"), |ui| {
                text(ui, &mut app.name, NAME_CHARS)
            });
        });
        with_hint(ui, &t("apps-command-note"), |ui| {
            row(ui, &t("apps-command"), |ui| {
                text(ui, &mut app.command, usize::MAX);
                self.browse |= ui.button(t("transfer-browse")).clicked();
            });
        });
        let hovered = drop_zone::hovered(ui.ctx());
        let state = State::of(hovered.as_deref(), Self::accepts);
        let key = match state {
            State::Reject => "apps-drop-reject",
            _ => "apps-drop",
        };
        with_hint(ui, &t("apps-command-note"), |ui| {
            row(ui, "", |ui| drop_zone::zone(ui, FIELD_WIDTH, state, t(key)));
        });
        with_hint(ui, &t("apps-send-note"), |ui| {
            row(ui, &t("apps-send"), |ui| {
                let options = [
                    (Send::Nothing, "apps-send-nothing"),
                    (Send::File, "apps-send-file"),
                    (Send::Folder, "apps-send-folder"),
                ];
                combo(ui, i18n, "send", &mut app.send, &options);
            });
        });
        if cfg!(windows) {
            row(ui, &t("apps-window"), |ui| {
                let options = [
                    (WindowState::Normal, "apps-window-normal"),
                    (WindowState::Maximized, "apps-window-maximized"),
                    (WindowState::Minimized, "apps-window-minimized"),
                ];
                combo(ui, i18n, "window", &mut app.window, &options);
            });
            with_hint(ui, &t("apps-verb-note"), |ui| {
                row(ui, &t("apps-verb"), |ui| {
                    text(ui, &mut app.verb, NAME_CHARS)
                });
            });
        }
        ui.checkbox(&mut app.inner_path, t("apps-inner-path"));
        ui.checkbox(&mut app.archive_as_folder, t("apps-archive-as-folder"));
        let exit = i18n.tr_args("apps-exit-after", &[("app", crate::app_info::APP_NAME)]);
        ui.checkbox(&mut app.exit_after, exit);
        ui.checkbox(&mut app.separator, t("apps-separator"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let button = |ui: &mut egui::Ui, enabled: bool, key: &str| {
                ui.add_enabled(enabled, egui::Button::new(t(key))).clicked()
            };
            let up = button(ui, i > 0, "apps-up");
            let down = button(ui, i + 1 < APPS, "apps-down");
            if button(ui, true, "apps-clear") {
                self.draft.value[i] = App::default();
            }
            if up || down {
                let to = if up { i - 1 } else { i + 1 };
                self.draft.value.swap(i, to);
                self.selected = to;
            }
        });
    }
}

/// 左の一覧に出す、番号と名前。
fn list_item((i, app): (usize, &App)) -> (usize, String) {
    let mut name: String = app.name.chars().take(LIST_CHARS).collect();
    if name.len() < app.name.len() {
        name.push('…');
    }
    (i, format!("{}  {name}", i + 1))
}

fn combo<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    i18n: &I18n,
    id: &str,
    value: &mut T,
    options: &[(T, &str)],
) {
    let current = options.iter().find(|(v, _)| v == value);
    egui::ComboBox::from_id_salt(id)
        .width(FIELD_WIDTH)
        .selected_text(current.map(|(_, k)| i18n.tr(k)).unwrap_or_default())
        .show_ui(ui, |ui| {
            for (v, key) in options {
                ui.selectable_value(value, *v, i18n.tr(key));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_fills_the_name() {
        let i18n = I18n::new(crate::i18n::Language::En);
        let mut d = AppsDialog::new(&[], &i18n);
        d.selected = 2;
        d.set_program(Path::new("/opt/Some Long Painting App.exe"));
        assert_eq!(d.apps()[2].name, "Some Long Painting App");
        assert_eq!(d.apps()[2].command, "/opt/Some Long Painting App.exe");
        assert_eq!(list_item((2, &d.apps()[2])).1, "3  Some Long Pain…");
    }
}
