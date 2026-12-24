//! キーとマウスの設定の画面（「その他 > キー設定」「その他 > マウス設定」。シート No.174〜No.176）。

use egui::{PointerButton, Vec2, vec2};

use crate::command::{self, COMMANDS, Command, Group};
use crate::dialog;
use crate::draft::Draft;
use crate::help::Topic;
use crate::i18n::I18n;
use crate::keymap::{self, KeySettings, MAX_KEYS, Shortcut};
use crate::mouse::{self, BUTTONS, Drag, MouseSettings, Trigger};
use crate::settings::{InputSettings, ZoomDrag};
use crate::settings_dialog::{
    Outcome, buttons, page_spacing, row, section, steady, tabbed, with_hint,
};
use crate::settings_search::{self, Entry, Found, Scanner};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputTab {
    Keys,
    Mouse,
    MouseOptions,
}

impl InputTab {
    const ALL: [InputTab; 3] = [InputTab::Keys, InputTab::Mouse, InputTab::MouseOptions];

    fn key(self) -> &'static str {
        match self {
            InputTab::Keys => "input-tab-keys",
            InputTab::Mouse => "input-tab-mouse",
            InputTab::MouseOptions => "input-tab-mouse-options",
        }
    }

    fn topic(self) -> Topic {
        match self {
            InputTab::Keys => Topic::Keys,
            InputTab::Mouse => Topic::Mouse,
            InputTab::MouseOptions => Topic::MouseOptions,
        }
    }
}

const CONTENT_SIZE: Vec2 = vec2(480.0, 500.0);
/// 選んだ機能のキーを直す欄の高さ。
const EDITOR_HEIGHT: f32 = 96.0;

pub struct InputDialog {
    draft: Draft<InputSettings>,
    pub tab: InputTab,
    selected: &'static Command,
    /// 割り当てるキーが押されるのを待っている。
    capturing: bool,
    /// 最後に割り当てたときの知らせ。
    notice: String,
    /// マウスの割り当ての、押しながらのボタン。
    held: Option<PointerButton>,
    /// 検索で選んだ機能を、見える所までスクロールする。
    reveal: bool,
    /// 次に描くときに、いちばん手前に出す。
    raise: bool,
}

/// 設定の検索で選んだときに開く場所。
#[derive(Clone, Copy)]
pub enum InputTarget {
    Key(&'static Command),
    /// 押しながらのボタンも合わせる。
    Mouse(Option<PointerButton>),
    MouseOptions,
}

/// 設定の検索で探せるもの。
pub fn entries(
    scanner: &Scanner,
    i18n: &I18n,
    settings: &InputSettings,
) -> Vec<Entry<InputTarget>> {
    let mut entries = Vec::new();
    let mut add = |tab: InputTab, target: InputTarget, found: Vec<Found>| {
        let page = i18n.tr(tab.key());
        entries.extend(
            found
                .into_iter()
                .map(|f| Entry::new(target, f.name, f.heading, &f.extra, &page)),
        );
    };
    let mut copy = InputDialog::new(settings, InputTab::MouseOptions);
    let (found, _) = scanner.scan(CONTENT_SIZE.x, |ui| copy.options_tab(ui, i18n));
    add(InputTab::MouseOptions, InputTarget::MouseOptions, found);
    // 「ドラッグ」は、押しながらのボタンを選ぶと出る。
    let mut names: Vec<String> = Vec::new();
    for held in [None, Some(PointerButton::Primary)] {
        copy.held = held;
        let (mut found, _) = scanner.scan(CONTENT_SIZE.x, |ui| copy.mouse_tab(ui, i18n));
        found.retain(|f| !names.contains(&f.name));
        names.extend(found.iter().map(|f| f.name.clone()));
        add(InputTab::Mouse, InputTarget::Mouse(held), found);
    }
    for tab in InputTab::ALL {
        let page = i18n.tr(tab.key());
        let target = match tab {
            InputTab::Keys => InputTarget::Key(&COMMANDS[0]),
            InputTab::Mouse => InputTarget::Mouse(None),
            InputTab::MouseOptions => InputTarget::MouseOptions,
        };
        entries.push(Entry::new(target, page.clone(), String::new(), &[], &page));
    }
    let page = i18n.tr(InputTab::Keys.key());
    for c in COMMANDS {
        let keys = keymap::keys_of(&settings.keys, c);
        let mut extra: Vec<String> = keys.into_iter().map(Shortcut::label).collect();
        extra.extend(c.action.note().map(|note| i18n.tr(note)));
        let heading = i18n.tr(c.group.label());
        let name = command_name(c, i18n);
        entries.push(Entry::new(
            InputTarget::Key(c),
            name,
            heading,
            &extra,
            &page,
        ));
    }
    entries
}

impl InputDialog {
    pub fn new(settings: &InputSettings, tab: InputTab) -> Self {
        Self {
            draft: Draft::new(settings.clone()),
            tab,
            selected: &COMMANDS[0],
            capturing: false,
            notice: String::new(),
            held: None,
            reveal: false,
            raise: false,
        }
    }

    /// 設定の検索で選んだ場所を、手前に出す。
    pub fn go(&mut self, target: InputTarget) {
        self.raise = true;
        self.capturing = false;
        self.tab = match target {
            InputTarget::Key(command) => {
                self.selected = command;
                self.notice.clear();
                self.reveal = true;
                InputTab::Keys
            }
            InputTarget::Mouse(held) => {
                self.held = held;
                InputTab::Mouse
            }
            InputTarget::MouseOptions => InputTab::MouseOptions,
        };
    }

    pub fn is_capturing(&self) -> bool {
        self.capturing
    }

    /// 待っているときに押されたキーを割り当てる。ほかの機能のキーなら、そちらから外す。
    pub fn capture(&mut self, key: Shortcut, i18n: &I18n) {
        self.capturing = false;
        let taken = assign(&mut self.draft.value.keys, self.selected, key);
        self.notice = match taken {
            Some(c) => i18n.tr_args(
                "input-key-taken",
                &[("key", &key.label()), ("command", &command_name(c, i18n))],
            ),
            None => String::new(),
        };
    }

    /// 画面を出す。`current` は今の設定。
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        current: &InputSettings,
    ) -> (Outcome, &InputSettings) {
        self.draft.follow(current);
        let mut outcome = Outcome::default();
        let open = dialog::show_tabbed(ctx, i18n, i18n.tr("input-title"), self.tab.topic(), |ui| {
            if std::mem::take(&mut self.raise) {
                ui.ctx().move_to_top(ui.layer_id());
            }
            let tabs = InputTab::ALL.map(|tab| (tab, i18n.tr(tab.key())));
            let mut tab = self.tab;
            let changed = tabbed(
                ui,
                &tabs,
                &mut tab,
                CONTENT_SIZE,
                |ui, tab, height| match tab {
                    InputTab::Keys => self.keys_tab(ui, i18n, height),
                    InputTab::Mouse => self.mouse_tab(ui, i18n),
                    InputTab::MouseOptions => self.options_tab(ui, i18n),
                },
            );
            self.tab = tab;
            if changed {
                self.capturing = false;
            }
            dialog::footer_line(ui, crate::app::DIALOG_TABBED_BOTTOM);
            outcome = buttons(ui, i18n, self.draft.is_changed());
        });
        outcome.close |= !open;
        (outcome, &self.draft.value)
    }

    fn keys_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n, height: f32) {
        let t = |k: &str| i18n.tr(k);
        let reveal = std::mem::take(&mut self.reveal);
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .max_height(height - EDITOR_HEIGHT)
            .show(ui, |ui| {
                for group in Group::ALL {
                    section(ui, &t(group.label()), |ui| {
                        for c in COMMANDS.iter().filter(|c| c.group == group) {
                            let keys = keymap::keys_of(&self.draft.value.keys, c);
                            let keys: Vec<_> = keys.into_iter().map(Shortcut::label).collect();
                            let button = egui::Button::selectable(
                                self.selected.id == c.id,
                                command_name(c, i18n),
                            )
                            .shortcut_text(keys.join("  "))
                            .min_size(vec2(ui.available_width(), 0.0));
                            let response = ui.add(button);
                            if reveal && self.selected.id == c.id {
                                response.scroll_to_me(Some(egui::Align::Center));
                            }
                            if with_note(response, c, i18n).clicked() {
                                self.selected = c;
                                self.capturing = false;
                                self.notice.clear();
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
            });
        ui.separator();
        let selected = self.selected;
        let mut keys = keymap::keys_of(&self.draft.value.keys, selected);
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(command_name(selected, i18n));
            for (i, key) in keys.clone().into_iter().enumerate() {
                ui.menu_button(key.label(), |ui| {
                    theme::menu_colors(ui);
                    if ui
                        .add_enabled(i > 0, egui::Button::new(t("input-key-first")))
                        .clicked()
                    {
                        keys[..=i].rotate_right(1);
                        changed = true;
                    }
                    if ui.button(t("input-key-remove")).clicked() {
                        keys.remove(i);
                        changed = true;
                    }
                });
            }
        });
        if changed {
            keymap::set_keys(&mut self.draft.value.keys, selected, &keys);
        }
        ui.horizontal(|ui| {
            if self.capturing {
                ui.colored_label(theme::palette().warn, t("input-key-press"));
                if ui.button(t("button-cancel")).clicked() {
                    self.capturing = false;
                }
                return;
            }
            let add = egui::Button::new(t("input-key-add"));
            if ui.add_enabled(keys.len() < MAX_KEYS, add).clicked() {
                self.capturing = true;
                self.notice.clear();
            }
            if ui.button(t("input-reset-one")).clicked() {
                // 既定のキーを、ほかの機能に付けていることがある。
                self.draft.value.keys.remove(selected.id);
                for key in keymap::default_keys(selected) {
                    assign(&mut self.draft.value.keys, selected, key);
                }
                self.notice.clear();
            }
            if ui.button(t("input-reset-all")).clicked() {
                self.draft.value.keys.clear();
                self.notice.clear();
            }
        });
        ui.weak(&self.notice);
    }

    fn mouse_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        page_spacing(ui);
        let t = |k: &str| i18n.tr(k);
        settings_search::whole(ui, |ui| {
            ui.label(t("input-held"));
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.held, None, t("input-held-none"));
                for b in BUTTONS {
                    ui.radio_value(&mut self.held, Some(b), t(button_label(b)));
                }
            });
        });
        ui.add_space(8.0);
        let held = self.held;
        let map = &mut self.draft.value.mouse;
        if let Some(b) = held {
            row(ui, &t("input-drag"), |ui| {
                let id = mouse::drag_id(b);
                let now = mouse::get(map, &id).to_owned();
                let label = |d: Option<Drag>| t(drag_label(d));
                let current = Drag::ALL.into_iter().find(|d| d.id() == now);
                let choices = Drag::ALL.into_iter().filter(|d| d.works_with(b)).map(Some);
                let texts = choices.clone().map(label);
                let shown = choice_button(ui, label(current), |ui| {
                    theme::menu_colors(ui);
                    for d in std::iter::once(None).chain(choices) {
                        if theme::menu_choice(ui, |ui| ui.radio(d == current, label(d))).clicked() {
                            mouse::set(map, &id, d.map_or("", Drag::id));
                        }
                    }
                });
                settings_search::mark_options(ui, shown.rect, texts);
            });
        }
        for trigger in Trigger::all().filter(|tr| held.is_none_or(|h| tr.works_with(h))) {
            row(ui, &trigger_label(trigger, i18n), |ui| {
                command_menu(ui, map, &trigger.id(held), i18n);
            });
        }
        ui.add_space(8.0);
        if ui.button(t("input-reset-all")).clicked() {
            map.clear();
        }
    }

    fn options_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        page_spacing(ui);
        let t = |k: &str| i18n.tr(k);
        let d = &mut self.draft.value;
        let percent = |value| {
            egui::DragValue::new(value)
                .range(10..=1000)
                .speed(1.0)
                .suffix(" %")
        };
        section(ui, &t("input-wheel"), |ui| {
            row(ui, &t("input-wheel-scroll"), |ui| {
                steady(
                    ui,
                    "2000.0 px",
                    egui::DragValue::new(&mut d.wheel_scroll)
                        .range(1.0..=2000.0)
                        .suffix(" px"),
                );
            });
            with_hint(ui, &t("input-wheel-sensitivity-note"), |ui| {
                row(ui, &t("input-wheel-sensitivity"), |ui| {
                    steady(ui, "1000 %", percent(&mut d.wheel_sensitivity));
                });
            });
        });
        ui.add_space(8.0);
        section(ui, &t("input-drag"), |ui| {
            row(ui, &t("input-drag-scroll"), |ui| {
                steady(ui, "1000 %", percent(&mut d.drag_scroll));
            });
            row(ui, &t("input-drag-zoom"), |ui| {
                steady(ui, "1000 %", percent(&mut d.drag_zoom));
            });
            row(ui, &t("input-drag-zoom-direction"), |ui| {
                for (dir, label) in ZoomDrag::ALL {
                    ui.radio_value(&mut d.drag_zoom_direction, dir, t(label));
                }
            });
            with_hint(ui, &t("input-drag-zoom-fast-note"), |ui| {
                ui.checkbox(&mut d.drag_zoom_fast, t("input-drag-zoom-fast"));
            });
            with_hint(ui, &t("input-drag-slack-note"), |ui| {
                row(ui, &t("input-drag-slack"), |ui| {
                    steady(
                        ui,
                        "100.0 px",
                        egui::DragValue::new(&mut d.drag_slack)
                            .range(0.0..=100.0)
                            .speed(0.1)
                            .suffix(" px"),
                    );
                });
            });
        });
        ui.add_space(8.0);
        section(ui, &t("menu-view-hover-scroll"), |ui| {
            with_hint(ui, &t("input-hover-margin-note"), |ui| {
                row(ui, &t("input-hover-margin"), |ui| {
                    steady(
                        ui,
                        "50 %",
                        egui::DragValue::new(&mut d.hover_margin)
                            .range(0..=50)
                            .speed(0.2)
                            .suffix(" %"),
                    );
                });
            });
            with_hint(ui, &t("input-hover-min-note"), |ui| {
                row(ui, &t("input-hover-min"), |ui| {
                    steady(
                        ui,
                        "10.0",
                        egui::DragValue::new(&mut d.hover_min)
                            .range(0.0..=10.0)
                            .speed(0.02)
                            .max_decimals(1),
                    );
                });
            });
        });
        ui.add_space(8.0);
        with_hint(ui, &t("input-gestures-note"), |ui| {
            ui.checkbox(&mut d.gestures, t("input-gestures"));
        });
        ui.add_space(8.0);
        section(ui, &t("input-click"), |ui| {
            ui.checkbox(
                &mut d.ignore_activating_click,
                t("input-ignore-activating-click"),
            );
        });
        ui.add_space(8.0);
        if ui.button(t("input-reset-all")).clicked() {
            *d = InputSettings {
                keys: std::mem::take(&mut d.keys),
                mouse: std::mem::take(&mut d.mouse),
                ..InputSettings::default()
            };
        }
    }
}

/// `key` を `command` に付ける。ほかの機能が使っていれば外して、その機能を返す。
fn assign(
    settings: &mut KeySettings,
    command: &Command,
    key: Shortcut,
) -> Option<&'static Command> {
    let mut taken = None;
    for c in COMMANDS.iter().filter(|c| c.id != command.id) {
        let mut keys = keymap::keys_of(settings, c);
        if keys.contains(&key) {
            keys.retain(|k| *k != key);
            keymap::set_keys(settings, c, &keys);
            taken = Some(c);
        }
    }
    let mut keys = keymap::keys_of(settings, command);
    if !keys.contains(&key) {
        keys.push(key);
        keymap::set_keys(settings, command, &keys);
    }
    taken
}

/// 機能の名前。メニューの項目の「…」は付けない。
pub fn command_name(command: &Command, i18n: &I18n) -> String {
    i18n.tr(command.label).trim_end_matches('…').to_owned()
}

/// 名前だけでは分かりにくい機能に、説明を付ける。
fn with_note(r: egui::Response, command: &Command, i18n: &I18n) -> egui::Response {
    match command.action.note() {
        Some(note) => r.on_hover_text(i18n.tr(note)),
        None => r,
    }
}

/// 押すとメニューで選べる欄。選択肢の一覧（ComboBox）と同じ見た目にする。
fn choice_button(
    ui: &mut egui::Ui,
    label: String,
    add: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    const WIDTH: f32 = 280.0;
    const ARROW: Vec2 = vec2(10.0, 6.0);
    let space = egui::Atom::custom(egui::IdSalt::new("arrow"), ARROW);
    let button = egui::Button::new(label)
        .right_text(space)
        .min_size(vec2(WIDTH, 0.0));
    let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, add);
    let right = response.rect.right() - ui.spacing().button_padding.x;
    let center = egui::pos2(right - ARROW.x / 2.0, response.rect.center().y);
    let arrow = egui::Rect::from_center_size(center, ARROW);
    let points = vec![arrow.left_top(), arrow.right_top(), arrow.center_bottom()];
    let color = ui.style().interact(&response).fg_stroke.color;
    let none = egui::Stroke::NONE;
    ui.painter()
        .add(egui::Shape::convex_polygon(points, color, none));
    response
}

/// 機能を選ぶメニュー。
fn command_menu(ui: &mut egui::Ui, map: &mut MouseSettings, id: &str, i18n: &I18n) {
    let now = mouse::get(map, id).to_owned();
    let label =
        command::by_id(&now).map_or_else(|| i18n.tr("input-none"), |c| command_name(c, i18n));
    choice_button(ui, label, |ui| {
        theme::menu_colors(ui);
        if theme::menu_choice(ui, |ui| ui.radio(now.is_empty(), i18n.tr("input-none"))).clicked() {
            mouse::set(map, id, "");
        }
        for group in Group::ALL {
            ui.menu_button(i18n.tr(group.label()), |ui| {
                theme::menu_colors(ui);
                for c in COMMANDS.iter().filter(|c| c.group == group) {
                    let name = command_name(c, i18n);
                    let r = theme::menu_choice(ui, |ui| ui.radio(now == c.id, name));
                    if with_note(r, c, i18n).clicked() {
                        mouse::set(map, id, c.id);
                    }
                }
            });
        }
    });
}

pub fn button_label(b: PointerButton) -> &'static str {
    match b {
        PointerButton::Primary => "input-button-left",
        PointerButton::Secondary => "input-button-right",
        PointerButton::Middle => "input-button-middle",
        PointerButton::Extra1 => "input-button-x1",
        PointerButton::Extra2 => "input-button-x2",
    }
}

pub fn trigger_label(trigger: Trigger, i18n: &I18n) -> String {
    let button = |key, b| i18n.tr_args(key, &[("button", &i18n.tr(button_label(b)))]);
    match trigger {
        Trigger::Click(b) => button("input-click-of", b),
        Trigger::DoubleClick(b) => button("input-double-click-of", b),
        Trigger::WheelUp => i18n.tr("input-wheel-up"),
        Trigger::WheelDown => i18n.tr("input-wheel-down"),
    }
}

pub fn drag_label(d: Option<Drag>) -> &'static str {
    match d {
        None => "input-none",
        Some(Drag::Scroll) => "input-drag-to-scroll",
        Some(Drag::Zoom) => "input-drag-to-zoom",
        Some(Drag::MoveWindow) => "input-drag-to-move-window",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assigning_a_used_key_moves_it() {
        let mut s = KeySettings::new();
        let (reload, jump) = (
            command::by_id("reload").unwrap(),
            command::by_id("jump").unwrap(),
        );
        let j = Shortcut::parse("J").unwrap();
        assert_eq!(assign(&mut s, reload, j).unwrap().id, "jump");
        assert_eq!(keymap::keys_of(&s, reload).len(), 2);
        assert!(keymap::keys_of(&s, jump).is_empty());
        assert_eq!(assign(&mut s, jump, j).unwrap().id, "reload");
        assert!(s.is_empty());
    }
}
