//! 大きさを変えるダイアログ：拡大縮小、画像サイズ、角度を決めた回転（シート No.60〜No.63・No.117〜No.119）。

use egui::{Context, DragValue, Sense, Ui, vec2};
use serde::{Deserialize, Serialize};

use crate::app::{focus_number, human_size};
use crate::dialog;
use crate::edit::{Canvas, Op, Resize};
use crate::edit_dialogs::{MAX_PIXELS, MAX_SIDE, Outcome, buttons, finish};
use crate::help::Topic;
use crate::i18n::I18n;
use crate::print::DEFAULT_DPI;
use crate::resample::Method;
use crate::settings_dialog::{method_box, row, section, section_row, steady, sub_row, with_hint};

const WIDTH: f32 = 430.0;
const SPACING: f32 = 8.0;
/// 長さと解像度の欄に入る、いちばん長い値。
const WIDEST: &str = "10000.00";
const CM_PER_INCH: f64 = 2.54;

/// 長さの単位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Pixel,
    Percent,
    Cm,
    Mm,
    Inch,
}

impl Unit {
    /// 印刷の大きさに使うもの。
    const PRINT: [Unit; 3] = [Unit::Cm, Unit::Mm, Unit::Inch];
    const ALL: [Unit; 5] = [Unit::Pixel, Unit::Percent, Unit::Cm, Unit::Mm, Unit::Inch];

    fn label(self) -> &'static str {
        match self {
            Unit::Pixel => "unit-pixel",
            Unit::Percent => "unit-percent",
            Unit::Cm => "unit-cm",
            Unit::Mm => "unit-mm",
            Unit::Inch => "unit-inch",
        }
    }

    /// この単位の 1 が、何画素か。`full` は 100% の画素数。
    fn pixels(self, full: u32, dpi: f32) -> f64 {
        let dpi = f64::from(dpi);
        match self {
            Unit::Pixel => 1.0,
            Unit::Percent => f64::from(full) / 100.0,
            Unit::Cm => dpi / CM_PER_INCH,
            Unit::Mm => dpi / CM_PER_INCH / 10.0,
            Unit::Inch => dpi,
        }
    }

    fn choose(&mut self, ui: &mut Ui, i18n: &I18n, id: &str, all: &[Unit]) {
        egui::ComboBox::from_id_salt(id)
            .width(80.0)
            .selected_text(i18n.tr(self.label()))
            .show_ui(ui, |ui| {
                for unit in all {
                    ui.selectable_value(self, *unit, i18n.tr(unit.label()));
                }
            });
    }
}

/// 広がった所の色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Background {
    pub transparent: bool,
    pub color: [u8; 3],
}

impl Default for Background {
    fn default() -> Self {
        Self {
            transparent: false,
            color: [255; 3],
        }
    }
}

impl Background {
    pub fn rgba(&self) -> [u8; 4] {
        let [r, g, b] = self.color;
        match self.transparent {
            true => [0; 4],
            false => [r, g, b, 255],
        }
    }

    fn choose(&mut self, ui: &mut Ui, i18n: &I18n) {
        row(ui, &i18n.tr("new-background"), |ui| {
            ui.radio_value(&mut self.transparent, false, i18n.tr("new-color"));
            crate::theme::color_button(ui, &mut self.color);
            ui.radio_value(&mut self.transparent, true, i18n.tr("new-transparent"));
        });
    }
}

/// 次に出したときのために覚えておく、大きさを変える設定。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SizeSettings {
    pub shrink: Method,
    pub enlarge: Method,
    pub linear_light: bool,
    pub sharpen: bool,
    pub keep_ratio: bool,
    pub print_unit: Unit,
    /// 解像度を、1 cm あたりの画素数で出す。
    pub dots_per_cm: bool,
    pub canvas_unit: Unit,
    pub canvas_keep_ratio: bool,
    pub background: Background,
}

impl Default for SizeSettings {
    fn default() -> Self {
        Self {
            shrink: Method::Lanczos3,
            enlarge: Method::Lanczos3,
            linear_light: true,
            sharpen: false,
            keep_ratio: true,
            print_unit: Unit::Cm,
            dots_per_cm: false,
            canvas_unit: Unit::Pixel,
            canvas_keep_ratio: false,
            background: Background::default(),
        }
    }
}

fn data_size((width, height): (u32, u32)) -> String {
    human_size(u64::from(width) * u64::from(height) * 4)
}

fn is_usable((width, height): (u32, u32)) -> bool {
    u64::from(width) * u64::from(height) <= MAX_PIXELS
}

fn show_size(ui: &mut Ui, i18n: &I18n, key: &str, size: (u32, u32)) {
    row(ui, &i18n.tr(key), |ui| {
        ui.label(format!("{} × {}", size.0, size.1));
        ui.weak(data_size(size));
    });
}

/// `value`（画素）を、`per` 画素を 1 とする単位で入力する。
fn length(ui: &mut Ui, value: &mut u32, per: f64) -> bool {
    length_focused(ui, value, per, &mut false)
}

/// `focus` が true なら、すぐに打てるよう入力を向ける。
fn length_focused(ui: &mut Ui, value: &mut u32, per: f64, focus: &mut bool) -> bool {
    let mut shown = f64::from(*value) / per;
    let decimals = if per == 1.0 { 0 } else { 2 };
    let drag = DragValue::new(&mut shown)
        .range(1.0 / per..=f64::from(MAX_SIDE) / per)
        .speed(1.0 / per)
        .max_decimals(decimals);
    let drag = drag.min_decimals(decimals);
    let widest = format!("{:.decimals$}", f64::from(MAX_SIDE) / per);
    // 単位が違っても、欄の幅をそろえる。
    let widest = std::cmp::max_by_key(widest.as_str(), WIDEST, |s| s.len());
    let response = steady(ui, widest, drag);
    if std::mem::take(focus) {
        focus_number(ui.ctx(), &response);
    }
    let changed = response.changed();
    if changed {
        *value = (shown * per).round().clamp(1.0, f64::from(MAX_SIDE)) as u32;
    }
    changed
}

/// 縦横比を保って、`from` を `to` にしたときの、もう一方の長さ。
fn follow(other: u32, from: u32, to: u32) -> u32 {
    let scaled = f64::from(other) * f64::from(to) / f64::from(from);
    scaled.round().clamp(1.0, f64::from(MAX_SIDE)) as u32
}

/// 拡大縮小と、解像度の変更。
pub struct ResizeDialog {
    pub draft: SizeSettings,
    before: (u32, u32),
    size: (u32, u32),
    opened: bool,
    /// 画素の数を変える（外すと、解像度だけを変える）。
    resample: bool,
    known_dpi: Option<(f32, f32)>,
    dpi: (f32, f32),
}

impl ResizeDialog {
    pub fn new(draft: SizeSettings, size: (u32, u32), dpi: Option<(f32, f32)>) -> Self {
        Self {
            draft,
            before: size,
            size,
            opened: true,
            resample: true,
            known_dpi: dpi,
            dpi: dpi.unwrap_or((DEFAULT_DPI, DEFAULT_DPI)),
        }
    }

    fn set_width(&mut self, width: u32) {
        self.size.0 = width;
        if self.draft.keep_ratio {
            self.size.1 = follow(self.before.1, self.before.0, width);
        }
    }

    fn set_height(&mut self, height: u32) {
        self.size.1 = height;
        if self.draft.keep_ratio {
            self.size.0 = follow(self.before.0, self.before.1, height);
        }
    }

    pub fn show(&mut self, ctx: &Context, i18n: &I18n) -> Outcome {
        let t = |k: &str| i18n.tr(k);
        let mut outcome = Outcome::Open;
        let open = dialog::show(ctx, i18n, t("resize-title"), Some(Topic::Resize), |ui| {
            ui.set_width(WIDTH);
            show_size(ui, i18n, "resize-before", self.before);
            ui.add_space(SPACING);
            with_hint(ui, &t("resize-resample-note"), |ui| {
                if ui
                    .checkbox(&mut self.resample, t("resize-resample"))
                    .changed()
                    && !self.resample
                {
                    self.size = self.before;
                }
            });
            ui.add_enabled_ui(self.resample, |ui| {
                ui.indent("resize-pixels", |ui| self.pixels(ui, i18n));
            });
            ui.add_space(SPACING);
            self.print(ui, i18n);
            outcome = buttons(ui, i18n, "button-ok", is_usable(self.size));
        });
        finish(ctx, open, outcome, is_usable(self.size))
    }

    fn pixels(&mut self, ui: &mut Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        sub_row(ui, &t("resize-after"), |ui| {
            let (mut w, mut h) = self.size;
            if length_focused(ui, &mut w, 1.0, &mut self.opened) {
                self.set_width(w);
            }
            ui.label("×");
            if length(ui, &mut h, 1.0) {
                self.set_height(h);
            }
            ui.weak(data_size(self.size));
            if !is_usable(self.size) {
                crate::theme::warn_label(ui, t("new-too-large"));
            }
        });
        sub_row(ui, &t("resize-ratio"), |ui| {
            let (mut w, mut h) = self.size;
            if length(ui, &mut w, f64::from(self.before.0) / 100.0) {
                self.set_width(w);
            }
            ui.label("×");
            if length(ui, &mut h, f64::from(self.before.1) / 100.0) {
                self.set_height(h);
            }
            ui.label("%");
            let (w, h) = self.size;
            if ui.button(t("resize-half")).clicked() {
                self.size = ((w / 2).max(1), (h / 2).max(1));
            }
            if ui.button(t("resize-double")).clicked() {
                self.size = (
                    w.saturating_mul(2).min(MAX_SIDE),
                    h.saturating_mul(2).min(MAX_SIDE),
                );
            }
        });
        let d = &mut self.draft;
        if ui
            .checkbox(&mut d.keep_ratio, t("resize-keep-ratio"))
            .changed()
            && d.keep_ratio
        {
            self.size.1 = follow(self.before.1, self.before.0, self.size.0);
        }
        ui.add_space(SPACING);
        let d = &mut self.draft;
        sub_row(ui, &t("resize-shrink"), |ui| {
            method_box(ui, "resize-shrink", &mut d.shrink);
        });
        sub_row(ui, &t("resize-enlarge"), |ui| {
            method_box(ui, "resize-enlarge", &mut d.enlarge);
        });
        with_hint(ui, &t("resize-linear-note"), |ui| {
            ui.checkbox(&mut d.linear_light, t("resize-linear"));
        });
        with_hint(ui, &t("resize-sharpen-note"), |ui| {
            ui.checkbox(&mut d.sharpen, t("resize-sharpen"));
        });
    }

    fn print(&mut self, ui: &mut Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        section(ui, &t("resize-print"), |ui| {
            section_row(ui, &t("resize-dpi"), |ui| {
                let per = if self.draft.dots_per_cm {
                    CM_PER_INCH
                } else {
                    1.0
                };
                let edit = |ui: &mut Ui, dpi: &mut f32| {
                    let mut shown = f64::from(*dpi) / per;
                    let drag = DragValue::new(&mut shown).range(1.0..=10_000.0);
                    let changed = steady(ui, WIDEST, drag.max_decimals(2)).changed();
                    if changed {
                        *dpi = (shown * per) as f32;
                    }
                    changed
                };
                let same = self.dpi.0 == self.dpi.1;
                let (mut x, mut y) = self.dpi;
                if edit(ui, &mut x) {
                    // 縦と横が同じなら、同じままにする。
                    self.dpi = (x, if same { x } else { y });
                }
                ui.label("×");
                if edit(ui, &mut y) {
                    self.dpi.1 = y;
                }
                egui::ComboBox::from_id_salt("dpi-unit")
                    .width(80.0)
                    .selected_text(match self.draft.dots_per_cm {
                        true => "dot/cm",
                        false => "dpi",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.draft.dots_per_cm, false, "dpi");
                        ui.selectable_value(&mut self.draft.dots_per_cm, true, "dot/cm");
                    });
            });
            section_row(ui, &t("resize-print-size"), |ui| {
                let unit = self.draft.print_unit;
                let per = |dpi: f32| unit.pixels(0, dpi);
                // 画素の数を変えないなら、印刷の大きさに合わせて解像度を変える。
                if self.resample {
                    let (mut w, mut h) = self.size;
                    if length(ui, &mut w, per(self.dpi.0)) {
                        self.set_width(w);
                    }
                    ui.label("×");
                    if length(ui, &mut h, per(self.dpi.1)) {
                        self.set_height(h);
                    }
                } else {
                    let one = per(1.0);
                    let edit = |ui: &mut Ui, pixels: u32, dpi: f32| {
                        let mut shown = f64::from(pixels) / per(dpi);
                        let drag = DragValue::new(&mut shown).range(0.01..=100_000.0);
                        let changed =
                            steady(ui, WIDEST, drag.speed(0.05).max_decimals(2)).changed();
                        let new = f64::from(pixels) / (shown * one);
                        changed.then_some(new.clamp(1.0, 10_000.0) as f32)
                    };
                    let (x, y) = self.dpi;
                    if let Some(new) = edit(ui, self.size.0, x) {
                        self.dpi = (new, y * new / x);
                    }
                    ui.label("×");
                    if let Some(new) = edit(ui, self.size.1, y) {
                        self.dpi = (x * new / y, new);
                    }
                }
                self.draft
                    .print_unit
                    .choose(ui, i18n, "print-unit", &Unit::PRINT);
            });
            if self.known_dpi.is_none() {
                ui.weak(t("resize-no-dpi"));
            }
        });
    }

    /// 決めた加工。何も変えないなら None。
    pub fn op(&self) -> Option<Op> {
        let start = self.known_dpi.unwrap_or((DEFAULT_DPI, DEFAULT_DPI));
        let dpi = (self.dpi != start).then_some(self.dpi);
        if self.size == self.before && dpi.is_none() {
            return None;
        }
        let d = &self.draft;
        Some(Op::Resize(Resize {
            width: self.size.0,
            height: self.size.1,
            shrink: d.shrink,
            enlarge: d.enlarge,
            linear_light: d.linear_light,
            sharpen: d.sharpen,
            dpi,
        }))
    }
}

/// 画像サイズ：周りに余白を付けたり、切り取ったりする。
pub struct CanvasDialog {
    pub draft: SizeSettings,
    before: (u32, u32),
    size: (u32, u32),
    dpi: (f32, f32),
    /// 元の画像を寄せる所（0〜2 の、横と縦）。
    anchor: (u8, u8),
}

impl CanvasDialog {
    pub fn new(draft: SizeSettings, size: (u32, u32), dpi: Option<(f32, f32)>) -> Self {
        Self {
            draft,
            before: size,
            size,
            dpi: dpi.unwrap_or((DEFAULT_DPI, DEFAULT_DPI)),
            anchor: (1, 1),
        }
    }

    pub fn show(&mut self, ctx: &Context, i18n: &I18n) -> Outcome {
        let t = |k: &str| i18n.tr(k);
        let mut outcome = Outcome::Open;
        let open = dialog::show(ctx, i18n, t("canvas-title"), Some(Topic::Canvas), |ui| {
            ui.set_width(WIDTH);
            show_size(ui, i18n, "resize-before", self.before);
            show_size(ui, i18n, "resize-after", self.size);
            ui.add_space(SPACING);
            let d = &mut self.draft;
            row(ui, &t("new-size"), |ui| {
                let unit = d.canvas_unit;
                let (w, h) = self.before;
                if length(ui, &mut self.size.0, unit.pixels(w, self.dpi.0)) && d.canvas_keep_ratio {
                    self.size.1 = follow(h, w, self.size.0);
                }
                ui.label("×");
                if length(ui, &mut self.size.1, unit.pixels(h, self.dpi.1)) && d.canvas_keep_ratio {
                    self.size.0 = follow(w, h, self.size.1);
                }
                d.canvas_unit.choose(ui, i18n, "canvas-unit", &Unit::ALL);
            });
            let keep = &mut d.canvas_keep_ratio;
            if ui.checkbox(keep, t("resize-keep-ratio")).changed() && *keep {
                self.size.1 = follow(self.before.1, self.before.0, self.size.0);
            }
            ui.add_space(SPACING);
            row(ui, &t("canvas-anchor"), |ui| self.anchors(ui, i18n));
            ui.add_space(SPACING);
            self.draft.background.choose(ui, i18n);
            if !is_usable(self.size) {
                crate::theme::warn_label(ui, t("new-too-large"));
            }
            outcome = buttons(ui, i18n, "button-ok", is_usable(self.size));
        });
        finish(ctx, open, outcome, is_usable(self.size))
    }

    /// 9つのますから、寄せる所を選ぶ。
    fn anchors(&mut self, ui: &mut Ui, i18n: &I18n) {
        const CELL: f32 = 22.0;
        let note = i18n.tr("canvas-anchor-note");
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            for y in 0..3 {
                ui.horizontal(|ui| {
                    for x in 0..3 {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
                        let on = self.anchor == (x, y);
                        let visuals = ui.style().interact_selectable(&response, on);
                        ui.painter().rect_filled(rect, 3.0, visuals.bg_fill);
                        if on {
                            let inner = rect.shrink(6.0);
                            ui.painter()
                                .rect_filled(inner, 2.0, visuals.fg_stroke.color);
                        }
                        if response.on_hover_text(&note).clicked() {
                            self.anchor = (x, y);
                        }
                    }
                });
            }
        });
    }

    pub fn op(&self) -> Option<Op> {
        let shift = |before: u32, after: u32, anchor: u8| {
            (i64::from(after) - i64::from(before)) * i64::from(anchor) / 2
        };
        (self.size != self.before).then(|| {
            Op::Canvas(Canvas {
                width: self.size.0,
                height: self.size.1,
                x: shift(self.before.0, self.size.0, self.anchor.0),
                y: shift(self.before.1, self.size.1, self.anchor.1),
                background: self.draft.background.rgba(),
            })
        })
    }
}

/// 角度を決めた回転。
pub struct RotateDialog {
    pub draft: SizeSettings,
    degrees: f64,
    opened: bool,
}

impl RotateDialog {
    pub fn new(draft: SizeSettings) -> Self {
        Self {
            draft,
            degrees: 0.0,
            opened: true,
        }
    }

    pub fn show(&mut self, ctx: &Context, i18n: &I18n) -> Outcome {
        let t = |k: &str| i18n.tr(k);
        let mut outcome = Outcome::Open;
        let usable = self.degrees.rem_euclid(360.0) != 0.0;
        let open = dialog::show(ctx, i18n, t("rotate-title"), Some(Topic::Rotate), |ui| {
            ui.set_width(WIDTH);
            with_hint(ui, &t("rotate-angle-note"), |ui| {
                row(ui, &t("rotate-angle"), |ui| {
                    let drag = DragValue::new(&mut self.degrees);
                    let drag = drag.range(-360.0..=360.0).speed(0.1).max_decimals(3);
                    let response = steady(ui, "-360.000°", drag.suffix("°"));
                    if std::mem::take(&mut self.opened) {
                        focus_number(ctx, &response);
                    }
                });
            });
            self.draft.background.choose(ui, i18n);
            outcome = buttons(ui, i18n, "button-ok", usable);
        });
        finish(ctx, open, outcome, usable)
    }

    pub fn op(&self) -> Option<Op> {
        let background = self.draft.background.rgba();
        Some(Op::Rotate(self.degrees, background))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_follow_the_ratio() {
        let mut d = ResizeDialog::new(SizeSettings::default(), (300, 200), None);
        assert!(d.op().is_none());
        d.set_width(150);
        assert_eq!(d.size, (150, 100));
        d.set_height(1);
        assert_eq!(d.size, (2, 1));
        d.draft.keep_ratio = false;
        d.set_width(70);
        assert_eq!(d.size, (70, 1));
        let Some(Op::Resize(r)) = d.op() else {
            panic!("変えた");
        };
        assert_eq!((r.width, r.height, r.dpi), (70, 1, None));
        d.size = d.before;
        d.dpi = (300.0, 300.0);
        let Some(Op::Resize(r)) = d.op() else {
            panic!("解像度だけ変えた");
        };
        assert_eq!((r.width, r.height, r.dpi), (300, 200, Some((300.0, 300.0))));
    }

    #[test]
    fn units_and_anchors() {
        assert_eq!(Unit::Inch.pixels(500, 300.0), 300.0);
        assert!((Unit::Mm.pixels(500, 254.0) - 10.0).abs() < 1e-9);
        assert_eq!(Unit::Percent.pixels(500, 1.0), 5.0);
        let mut d = CanvasDialog::new(SizeSettings::default(), (100, 50), None);
        assert!(d.op().is_none());
        d.size = (120, 20);
        for (anchor, want) in [((0, 0), (0, 0)), ((1, 1), (10, -15)), ((2, 2), (20, -30))] {
            d.anchor = anchor;
            let Some(Op::Canvas(c)) = d.op() else {
                panic!("変えた");
            };
            assert_eq!((c.x, c.y), want);
        }
    }
}
