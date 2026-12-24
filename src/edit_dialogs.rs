//! 編集のダイアログ：選択範囲、選択範囲の単位、新規作成（シート No.52・No.53・No.56）。

use egui::{Context, Rect};
use serde::{Deserialize, Serialize};

use crate::app::human_size;
use crate::dialog;
use crate::file_dialogs::take_enter;
use crate::help::Topic;
use crate::i18n::I18n;
use crate::save_dialog::button;
use crate::select::{Area, CustomUnit};
use crate::settings_dialog::{row, section, steady};

const WIDTH: f32 = 340.0;
const SPACING: f32 = 8.0;
/// 新しい画像の、縦と横の上限。
pub const MAX_SIDE: u32 = 65_535;
/// 新しい画像の、画素の数の上限（メモリで 2 GB）。
pub const MAX_PIXELS: u64 = 1 << 29;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Open,
    Close,
    Go,
}

/// 決めるボタンとキャンセルを並べて、押されたものを返す。
pub fn buttons(ui: &mut egui::Ui, i18n: &I18n, ok: &str, usable: bool) -> Outcome {
    let mut outcome = Outcome::Open;
    ui.add_space(SPACING);
    dialog::footer(ui, |ui| {
        ui.add_enabled_ui(usable, |ui| {
            if button(ui, &i18n.tr(ok), "Enter") {
                outcome = Outcome::Go;
            }
        });
        if button(ui, &i18n.tr("button-cancel"), "Esc") {
            outcome = Outcome::Close;
        }
    });
    outcome
}

pub fn finish(ctx: &Context, open: bool, outcome: Outcome, usable: bool) -> Outcome {
    if !open {
        Outcome::Close
    } else if outcome == Outcome::Open && usable && take_enter(ctx) {
        Outcome::Go
    } else {
        outcome
    }
}

/// 選択範囲を数値で決める。変えるとすぐに、画像の上の範囲も変わる。
pub struct AreaDialog {
    /// 出したときの範囲（キャンセルで戻す）。
    pub before: Option<Area>,
}

impl AreaDialog {
    pub fn show(
        &self,
        ctx: &Context,
        i18n: &I18n,
        view: Rect,
        size: (u32, u32),
        area: &mut Area,
    ) -> Outcome {
        let t = |k: &str| i18n.tr(k);
        let mut outcome = Outcome::Open;
        let title = t("select-title");
        let open = dialog::show_beside(ctx, i18n, title, Topic::Select, view, |ui| {
            ui.set_width(WIDTH);
            let (mut right, mut bottom) = area.last();
            let number = |ui: &mut egui::Ui, value: &mut u32, min: u32, max: u32| {
                let drag = egui::DragValue::new(value).range(min..=max).speed(1.0);
                steady(ui, &max.to_string(), drag).changed()
            };
            row(ui, &t("select-horizontal"), |ui| {
                if number(ui, &mut area.x, 0, size.0 - 1) {
                    right = right.max(area.x);
                    area.width = right - area.x + 1;
                }
                ui.label("–");
                if number(ui, &mut right, area.x, size.0 - 1) {
                    area.width = right - area.x + 1;
                }
            });
            row(ui, &t("select-vertical"), |ui| {
                if number(ui, &mut area.y, 0, size.1 - 1) {
                    bottom = bottom.max(area.y);
                    area.height = bottom - area.y + 1;
                }
                ui.label("–");
                if number(ui, &mut bottom, area.y, size.1 - 1) {
                    area.height = bottom - area.y + 1;
                }
            });
            row(ui, &t("select-size"), |ui| {
                number(ui, &mut area.width, 1, size.0 - area.x);
                ui.label("×");
                number(ui, &mut area.height, 1, size.1 - area.y);
            });
            ui.add_space(SPACING);
            row(ui, &t("select-image-size"), |ui| {
                ui.label(format!("{} × {}", size.0, size.1));
            });
            outcome = buttons(ui, i18n, "button-ok", true);
        });
        finish(ctx, open, outcome, true)
    }
}

/// 選択範囲の単位の「カスタム」。
pub struct UnitDialog {
    pub draft: CustomUnit,
}

impl UnitDialog {
    pub fn show(&mut self, ctx: &Context, i18n: &I18n) -> Outcome {
        let t = |k: &str| i18n.tr(k);
        let mut outcome = Outcome::Open;
        let title = t("select-unit-title");
        let open = dialog::show(ctx, i18n, title, Some(Topic::Select), |ui| {
            ui.set_width(WIDTH);
            for (value, key) in [
                (&mut self.draft.start, "select-unit-start"),
                (&mut self.draft.size, "select-unit-size"),
            ] {
                section(ui, &t(key), |ui| {
                    for (n, key) in value.iter_mut().zip(["select-unit-x", "select-unit-y"]) {
                        row(ui, &t(key), |ui| {
                            steady(
                                ui,
                                "4096",
                                egui::DragValue::new(n).range(1..=4096).speed(0.1),
                            );
                            for preset in [1, 8, 16] {
                                ui.selectable_value(n, preset, preset.to_string());
                            }
                        });
                    }
                });
                ui.add_space(SPACING);
            }
            outcome = buttons(ui, i18n, "button-ok", true);
        });
        finish(ctx, open, outcome, true)
    }
}

/// 新しい画像の設定（次に出したときのために覚えておく）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NewImage {
    pub width: u32,
    pub height: u32,
    pub transparent: bool,
    pub color: [u8; 3],
}

impl Default for NewImage {
    fn default() -> Self {
        Self {
            width: 640,
            height: 480,
            transparent: false,
            color: [255; 3],
        }
    }
}

impl NewImage {
    pub fn background(&self) -> [u8; 4] {
        let [r, g, b] = self.color;
        if self.transparent {
            [0; 4]
        } else {
            [r, g, b, 255]
        }
    }
}

pub struct NewDialog {
    pub draft: NewImage,
    pub name: String,
}

impl NewDialog {
    pub fn show(&mut self, ctx: &Context, i18n: &I18n) -> Outcome {
        let t = |k: &str| i18n.tr(k);
        let mut outcome = Outcome::Open;
        let d = &mut self.draft;
        let usable =
            |d: &NewImage| (1..=MAX_PIXELS).contains(&(u64::from(d.width) * u64::from(d.height)));
        let open = dialog::show(ctx, i18n, t("new-title"), Some(Topic::New), |ui| {
            ui.set_width(WIDTH);
            row(ui, &t("new-size"), |ui| {
                steady(
                    ui,
                    &MAX_SIDE.to_string(),
                    egui::DragValue::new(&mut d.width).range(1..=MAX_SIDE),
                );
                ui.label("×");
                steady(
                    ui,
                    &MAX_SIDE.to_string(),
                    egui::DragValue::new(&mut d.height).range(1..=MAX_SIDE),
                );
            });
            row(ui, &t("new-memory"), |ui| {
                ui.label(human_size(u64::from(d.width) * u64::from(d.height) * 4));
                if !usable(d) {
                    crate::theme::warn_label(ui, t("new-too-large"));
                }
            });
            ui.add_space(SPACING);
            row(ui, &t("new-background"), |ui| {
                ui.radio_value(&mut d.transparent, false, t("new-color"));
                crate::theme::color_button(ui, &mut d.color);
                ui.radio_value(&mut d.transparent, true, t("new-transparent"));
            });
            row(ui, &t("new-name"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY));
            });
            outcome = buttons(ui, i18n, "new-create", usable(d));
        });
        finish(ctx, open, outcome, usable(&self.draft))
    }
}
