//! 色の調整、シャープ、ぼかしのダイアログ（シート No.65〜No.67・No.70・No.72）。画像を見ながら決める。

use egui::{
    Color32, Context, DragValue, Rect, Sense, Shape, Slider, Stroke, StrokeKind, Ui, pos2, vec2,
};
use serde::{Deserialize, Serialize};

use crate::adjust::{
    Adjust, Blur, Brightness, GrayMethod, Histogram, Hue, Level, Sharpen, auto_level,
};
use crate::dialog;
use crate::edit_dialogs::{Outcome, buttons, finish};
use crate::help::Topic;
use crate::i18n::I18n;
use crate::settings_dialog::{check_row, row, steady, with_hint};

const SPACING: f32 = 8.0;
/// 値1つを2点の幅で描く。
const GRAPH_WIDTH: f32 = 512.0;
const GRAPH_HEIGHT: f32 = 110.0;
/// つまみが、左右にはみ出す幅。ダイアログの余白より小さくする。
const HANDLE: f32 = 7.0;
const SLIDER_WIDTH: f32 = 260.0;
/// 「色彩を統一」を付けたときの、始めの鮮やかさ。
const UNIFIED_SATURATION: f32 = 25.0;
const GAMMA: std::ops::RangeInclusive<f32> = 0.1..=9.99;

/// 変更前と変更後の見比べ方。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Compare {
    #[default]
    None,
    /// 1枚の画像を仕切り線で分け、左を変更前にする。
    Line,
    /// 左に変更前、右に変更後を並べる。
    Side,
}

impl Compare {
    pub const ALL: [(Compare, &'static str); 3] = [
        (Compare::None, "compare-none"),
        (Compare::Line, "compare-line"),
        (Compare::Side, "compare-side"),
    ];
}

/// 次に出したときのために覚えておく設定。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdjustSettings {
    pub preview: bool,
    pub compare: Compare,
    pub gray: GrayMethod,
    pub sharpen: Sharpen,
    pub blur: Blur,
}

impl Default for AdjustSettings {
    fn default() -> Self {
        Self {
            preview: true,
            compare: Compare::default(),
            gray: GrayMethod::default(),
            sharpen: Sharpen::default(),
            blur: Blur::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Levels,
    Brightness,
    Hue,
    Sharpen,
    Blur,
}

/// レベル調整の、決めている途中の値。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Levels {
    /// 赤・緑・青を別々に決める。
    each: bool,
    /// 別々に決めるときに、出している色（0〜2）。
    channel: usize,
    all: Level,
    rgb: [Level; 3],
}

impl Levels {
    fn current(&mut self) -> &mut Level {
        match self.each {
            true => &mut self.rgb[self.channel],
            false => &mut self.all,
        }
    }

    fn value(&self) -> [Level; 3] {
        match self.each {
            true => self.rgb,
            false => [self.all; 3],
        }
    }
}

pub struct AdjustDialog {
    kind: Kind,
    pub draft: AdjustSettings,
    levels: Levels,
    brightness: Brightness,
    hue: Hue,
}

impl AdjustDialog {
    pub fn new(kind: Kind, draft: AdjustSettings) -> Self {
        let hue = Hue {
            gray: draft.gray,
            ..Default::default()
        };
        Self {
            kind,
            draft,
            levels: Levels::default(),
            brightness: Brightness::default(),
            hue,
        }
    }

    /// 画素の数を数えたものが要るか。
    pub fn needs_histogram(&self) -> bool {
        self.kind == Kind::Levels
    }

    /// 決めた調整。何も変えないなら None。
    pub fn adjust(&self) -> Option<Adjust> {
        match self.kind {
            Kind::Levels => {
                let value = self.levels.value();
                (value != [Level::default(); 3]).then_some(Adjust::Levels(value))
            }
            Kind::Brightness => (self.brightness != Brightness::default())
                .then_some(Adjust::Brightness(self.brightness)),
            Kind::Hue => {
                let h = self.hue;
                let changes = h.unify || h.hue != 0.0 || h.saturation != 0.0 || h.lightness != 0.0;
                changes.then_some(Adjust::Hue(h))
            }
            Kind::Sharpen => {
                let s = self.draft.sharpen;
                (s.amount > 0.0).then_some(Adjust::Sharpen(s))
            }
            Kind::Blur => {
                let b = self.draft.blur;
                (b.transparency < 100.0).then_some(Adjust::Blur(b))
            }
        }
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        i18n: &I18n,
        view: Rect,
        histogram: Option<&Histogram>,
    ) -> Outcome {
        let t = |k: &str| i18n.tr(k);
        let (title, topic) = match self.kind {
            Kind::Levels => ("levels-title", Topic::Levels),
            Kind::Brightness => ("brightness-title", Topic::Brightness),
            Kind::Hue => ("hue-title", Topic::Hue),
            Kind::Sharpen => ("sharpen-title", Topic::Sharpen),
            Kind::Blur => ("blur-title", Topic::Blur),
        };
        let mut outcome = Outcome::Open;
        let open = dialog::show_beside(ctx, i18n, t(title), topic, view, |ui| {
            ui.spacing_mut().slider_width = SLIDER_WIDTH;
            match self.kind {
                Kind::Levels => self.levels(ui, i18n, histogram),
                Kind::Brightness => {
                    let b = &mut self.brightness;
                    let range = [-Brightness::MAX, Brightness::MAX];
                    let default = Brightness::default();
                    slider(
                        ui,
                        i18n,
                        "brightness-brightness",
                        &mut b.brightness,
                        range,
                        default.brightness,
                    );
                    slider(
                        ui,
                        i18n,
                        "brightness-contrast",
                        &mut b.contrast,
                        range,
                        default.contrast,
                    );
                    row(ui, &t("brightness-gamma"), |ui| {
                        // 対数にすると、ちょうど真ん中が 1 になる。
                        let slider = Slider::new(&mut b.gamma, 0.4..=2.5).logarithmic(true);
                        steady(ui, "2.50", slider.fixed_decimals(2));
                        back(
                            ui,
                            i18n,
                            format!("{:.2}", default.gamma),
                            &mut b.gamma,
                            default.gamma,
                        );
                    });
                }
                Kind::Hue => self.hue(ui, i18n),
                Kind::Sharpen => {
                    let s = &mut self.draft.sharpen;
                    let default = Sharpen::default();
                    radius(ui, i18n, &mut s.radius, default.radius);
                    percent(
                        ui,
                        i18n,
                        "sharpen-amount",
                        &mut s.amount,
                        500.0,
                        default.amount,
                    );
                    with_hint(ui, &t("sharpen-threshold-note"), |ui| {
                        slider(
                            ui,
                            i18n,
                            "sharpen-threshold",
                            &mut s.threshold,
                            [0.0, 255.0],
                            default.threshold,
                        );
                    });
                }
                Kind::Blur => {
                    let b = &mut self.draft.blur;
                    let default = Blur::default();
                    radius(ui, i18n, &mut b.radius, default.radius);
                    with_hint(ui, &t("blur-transparency-note"), |ui| {
                        percent(
                            ui,
                            i18n,
                            "blur-transparency",
                            &mut b.transparency,
                            100.0,
                            default.transparency,
                        );
                    });
                }
            }
            ui.add_space(SPACING);
            // 値を書き換えるボタンは、値の欄のすぐ下に、左端をそろえて並べる。
            row(ui, "", |ui| {
                if self.kind == Kind::Levels {
                    let auto = egui::Button::new(t("levels-auto"));
                    let auto = ui.add_enabled(histogram.is_some(), auto).clicked();
                    if let Some(histogram) = histogram.filter(|_| auto) {
                        self.auto(histogram);
                    }
                }
                if ui.button(t("adjust-reset")).clicked() {
                    self.reset();
                }
            });
            ui.add_space(SPACING);
            ui.checkbox(&mut self.draft.preview, t("adjust-preview"));
            ui.add_enabled_ui(self.draft.preview, |ui| {
                row(ui, &t("adjust-compare"), |ui| {
                    for (compare, key) in Compare::ALL {
                        ui.radio_value(&mut self.draft.compare, compare, t(key));
                    }
                });
            });
            outcome = buttons(ui, i18n, "button-ok", true);
        });
        self.draft.gray = self.hue.gray;
        finish(ctx, open, outcome, true)
    }

    /// 使われている幅を、いっぱいに広げる。
    fn auto(&mut self, histogram: &Histogram) {
        let l = &mut self.levels;
        if l.each {
            l.rgb = histogram.auto(true);
        } else {
            l.all = auto_level(&histogram.merged());
        }
    }

    fn reset(&mut self) {
        let shown = self.levels;
        self.levels = Levels {
            each: shown.each,
            channel: shown.channel,
            ..Default::default()
        };
        self.brightness = Brightness::default();
        self.hue = Hue {
            gray: self.hue.gray,
            ..Default::default()
        };
        match self.kind {
            Kind::Sharpen => self.draft.sharpen = Sharpen::default(),
            Kind::Blur => self.draft.blur = Blur::default(),
            _ => {}
        }
    }

    fn hue(&mut self, ui: &mut Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let h = &mut self.hue;
        let (hues, least, saturation) = match h.unify {
            true => ([0.0, 360.0], 0.0, UNIFIED_SATURATION),
            false => ([-180.0, 180.0], -100.0, 0.0),
        };
        let saturations = [least, 100.0];
        slider(ui, i18n, "hue-hue", &mut h.hue, hues, 0.0);
        slider(
            ui,
            i18n,
            "hue-saturation",
            &mut h.saturation,
            saturations,
            saturation,
        );
        slider(
            ui,
            i18n,
            "hue-lightness",
            &mut h.lightness,
            [-100.0, 100.0],
            0.0,
        );
        ui.add_space(SPACING);
        with_hint(ui, &t("hue-unify-note"), |ui| {
            if ui.checkbox(&mut h.unify, t("hue-unify")).changed() {
                // 範囲も意味も変わるので、使いやすい値から始める。
                h.hue = 0.0;
                h.saturation = if h.unify { UNIFIED_SATURATION } else { 0.0 };
            }
        });
        with_hint(ui, &t("hue-gray-note"), |ui| {
            row(ui, &t("hue-gray"), |ui| {
                for method in GrayMethod::ALL {
                    ui.radio_value(&mut h.gray, method, t(method.label()));
                }
            });
        });
    }

    fn levels(&mut self, ui: &mut Ui, i18n: &I18n, histogram: Option<&Histogram>) {
        let t = |k: &str| i18n.tr(k);
        let l = &mut self.levels;
        check_row(ui, &mut l.each, &t("levels-each"), |ui, each| {
            ui.add_enabled_ui(each, |ui| {
                for (i, key) in ["levels-red", "levels-green", "levels-blue"]
                    .into_iter()
                    .enumerate()
                {
                    ui.radio_value(&mut l.channel, i, t(key));
                }
            });
        });
        ui.add_space(SPACING);
        let palette = crate::theme::palette();
        let color = match (l.each, l.channel) {
            (false, _) => palette.graph,
            (true, i) => palette.channels[i],
        };
        let counts = histogram.map(|h| match l.each {
            true => h.0[l.channel],
            false => h.merged(),
        });
        graph(ui, counts.as_ref(), color);
        let level = l.current();
        let middle = f32::from(level.black)
            + f32::from(level.white - level.black) * 0.5f32.powf(level.gamma);
        let mut at = [f32::from(level.black), middle, f32::from(level.white)];
        let grays = [Color32::BLACK, Color32::GRAY, Color32::WHITE];
        match handles(ui, "levels-input", false, &mut at, grays) {
            Some(0) => level.black = (at[0].round() as u8).min(level.white - 1),
            Some(1) => {
                let range = f32::from(level.white - level.black);
                let t = ((at[1] - f32::from(level.black)) / range).clamp(0.001, 0.999);
                level.gamma = (t.log(0.5)).clamp(*GAMMA.start(), *GAMMA.end());
            }
            Some(_) => level.white = (at[2].round() as u8).max(level.black + 1),
            None => {}
        }
        row(ui, &t("levels-input"), |ui| {
            let black = DragValue::new(&mut level.black).range(0..=level.white - 1);
            steady(ui, "255", black);
            let gamma = DragValue::new(&mut level.gamma).range(GAMMA);
            steady(ui, "9.99", gamma.speed(0.01).fixed_decimals(2))
                .on_hover_text(t("brightness-gamma"));
            let white = DragValue::new(&mut level.white).range(level.black + 1..=255);
            steady(ui, "255", white);
            let mut now = (level.black, level.gamma, level.white);
            back(
                ui,
                i18n,
                "0 / 1.00 / 255".to_owned(),
                &mut now,
                (0, 1.0, 255),
            );
            (level.black, level.gamma, level.white) = now;
        });
        ui.add_space(SPACING);
        gradient(ui);
        let mut at = [f32::from(level.low), f32::from(level.high)];
        match handles(
            ui,
            "levels-output",
            true,
            &mut at,
            [Color32::BLACK, Color32::WHITE],
        ) {
            Some(0) => level.low = at[0].round() as u8,
            Some(_) => level.high = at[1].round() as u8,
            None => {}
        }
        with_hint(ui, &t("levels-output-note"), |ui| {
            row(ui, &t("levels-output"), |ui| {
                steady(ui, "255", DragValue::new(&mut level.low));
                steady(ui, "255", DragValue::new(&mut level.high));
                let mut now = (level.low, level.high);
                back(ui, i18n, "0 / 255".to_owned(), &mut now, (0, 255));
                (level.low, level.high) = now;
            });
        });
    }
}

/// 名前と、1 きざみのスライダーと、`default` に戻すボタン。
fn slider(ui: &mut Ui, i18n: &I18n, label: &str, value: &mut f32, range: [f32; 2], default: f32) {
    let [min, max] = range;
    let widest = [min, max].map(|v| format!("{v:.0}"));
    let widest = widest.iter().max_by_key(|s| s.len()).cloned();
    row(ui, &i18n.tr(label), |ui| {
        let slider = Slider::new(value, min..=max).step_by(1.0).fixed_decimals(0);
        steady(ui, &widest.unwrap_or_default(), slider);
        back(ui, i18n, format!("{default:.0}"), value, default);
    });
}

fn percent(ui: &mut Ui, i18n: &I18n, label: &str, value: &mut f32, max: f32, default: f32) {
    row(ui, &i18n.tr(label), |ui| {
        let slider = Slider::new(value, 0.0..=max).step_by(1.0);
        let slider = slider.fixed_decimals(0).suffix(" %");
        steady(ui, &format!("{max:.0} %"), slider);
        back(ui, i18n, format!("{default:.0} %"), value, default);
    });
}

fn radius(ui: &mut Ui, i18n: &I18n, value: &mut f32, default: f32) {
    row(ui, &i18n.tr("sharpen-radius"), |ui| {
        let slider = Slider::new(value, 0.1..=100.0).logarithmic(true);
        steady(ui, "100.0", slider.fixed_decimals(1));
        back(ui, i18n, format!("{default:.1}"), value, default);
    });
}

/// その項目だけを初期値に戻すボタン。MassiGra と同じように、戻る値を名前にする。
fn back<T: PartialEq>(ui: &mut Ui, i18n: &I18n, shown: String, value: &mut T, default: T) {
    let button = egui::Button::new(format!("<< {shown}"));
    if ui
        .add_enabled(*value != default, button)
        .on_hover_text(i18n.tr("adjust-back"))
        .clicked()
    {
        *value = default;
    }
}

/// 0〜255 の値の、`rect` の中での横の位置。
fn place(rect: Rect, value: f32) -> f32 {
    rect.left() + HANDLE + value / 255.0 * GRAPH_WIDTH
}

/// グラフと同じ幅の場所を取る。左右の端は、上下の行の名前とそろう。返す範囲は、つまみの分だけ広い。
fn across(ui: &mut Ui, height: f32, sense: Sense) -> (Rect, egui::Response) {
    let (id, rect) = ui.allocate_space(vec2(GRAPH_WIDTH, height));
    let rect = rect.expand2(vec2(HANDLE, 0.0));
    (rect, ui.interact(rect, id, sense))
}

/// 値ごとの画素の数の山。
fn graph(ui: &mut Ui, counts: Option<&[u64; 256]>, color: Color32) {
    let (rect, _) = across(ui, GRAPH_HEIGHT, Sense::hover());
    let inner = rect.shrink2(vec2(HANDLE, 0.0));
    let painter = ui.painter();
    painter.rect_filled(inner, 0.0, ui.visuals().extreme_bg_color);
    let line = ui.visuals().window_stroke;
    painter.rect_stroke(inner, 0.0, line, StrokeKind::Outside);
    let Some(counts) = counts else { return };
    let most = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
    for (i, count) in counts.iter().enumerate().filter(|(_, n)| **n > 0) {
        // 1つの値だけが飛び抜けていても、ほかの値が見えるように、平方根の高さにする。
        let height = ((*count as f32 / most).sqrt() * GRAPH_HEIGHT).max(1.0);
        let left = inner.left() + i as f32 * GRAPH_WIDTH / 256.0;
        let bar = Rect::from_min_max(
            pos2(left, inner.bottom() - height),
            pos2(left + GRAPH_WIDTH / 256.0, inner.bottom()),
        );
        painter.rect_filled(bar, 0.0, color);
    }
}

/// 黒から白への帯。
fn gradient(ui: &mut Ui) {
    let (rect, _) = across(ui, 14.0, Sense::hover());
    let inner = rect.shrink2(vec2(HANDLE, 0.0));
    let mut mesh = egui::Mesh::default();
    for (at, color) in [
        (inner.left_top(), Color32::BLACK),
        (inner.right_top(), Color32::WHITE),
        (inner.right_bottom(), Color32::WHITE),
        (inner.left_bottom(), Color32::BLACK),
    ] {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
    let line = ui.visuals().window_stroke;
    ui.painter()
        .rect_stroke(inner, 0.0, line, StrokeKind::Outside);
}

/// ドラッグで動かす三角のつまみ（0〜255）。動かしたら、その番号。`crossing` なら、左右を入れ替えられる。
fn handles<const N: usize>(
    ui: &mut Ui,
    id: &str,
    crossing: bool,
    values: &mut [f32; N],
    colors: [Color32; N],
) -> Option<usize> {
    let (rect, response) = across(ui, 14.0, Sense::click_and_drag());
    let (held, last) = (ui.scope_id().with(id), ui.scope_id().with((id, "last")));
    let mut moved = None;
    if let Some(at) = response.interact_pointer_pos() {
        let mut which = ui.data(|d| d.get_temp::<usize>(held));
        if which.is_none() {
            // 押した所にいちばん近いもの。
            let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(at).x;
            let distance = |i: usize| (place(rect, values[i]) - from).abs();
            let nearest = (0..N).map(distance).fold(f32::INFINITY, f32::min);
            let close: Vec<usize> = (0..N).filter(|i| distance(*i) <= nearest + 0.5).collect();
            let last = ui.data(|d| d.get_temp::<usize>(last));
            which = match crossing {
                // 重なっていたら、前に動かしたのでないほう（入れ替えられるように）。
                true => close.iter().find(|i| Some(**i) != last).or(close.first()),
                // 重なっていたら、動かす向きにあるほう。
                false if at.x < from => close.first(),
                false if at.x > from || close.len() == 1 => close.last(),
                false => None,
            }
            .copied();
        }
        if let Some(which) = which {
            ui.data_mut(|d| d.insert_temp(held, which));
            let value = (at.x - rect.left() - HANDLE) / GRAPH_WIDTH * 255.0;
            values[which] = value.clamp(0.0, 255.0);
            moved = Some(which);
        }
    } else {
        ui.data_mut(|d| {
            if let Some(which) = d.remove_temp::<usize>(held) {
                d.insert_temp(last, which);
            }
        });
    }
    let line = Stroke::new(1.0, ui.visuals().text_color());
    for (value, color) in values.iter().zip(colors) {
        let x = place(rect, *value);
        let (top, bottom) = (rect.top() + 1.0, rect.bottom() - 1.0);
        let points = vec![
            pos2(x, top),
            pos2(x + HANDLE - 1.0, bottom),
            pos2(x - HANDLE + 1.0, bottom),
        ];
        ui.painter().add(Shape::convex_polygon(points, color, line));
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_dialogs_change_nothing() {
        for kind in [Kind::Levels, Kind::Brightness, Kind::Hue] {
            let dialog = AdjustDialog::new(kind, AdjustSettings::default());
            assert!(dialog.adjust().is_none(), "{kind:?}");
        }
        for kind in [Kind::Sharpen, Kind::Blur] {
            let dialog = AdjustDialog::new(kind, AdjustSettings::default());
            assert!(dialog.adjust().is_some(), "{kind:?}");
        }
    }

    #[test]
    fn levels_keep_both_sets() {
        let mut dialog = AdjustDialog::new(Kind::Levels, AdjustSettings::default());
        dialog.levels.current().black = 10;
        dialog.levels.each = true;
        dialog.levels.channel = 2;
        assert!(dialog.adjust().is_none());
        dialog.levels.current().white = 200;
        let Some(Adjust::Levels([r, _, b])) = dialog.adjust() else {
            panic!("変えた");
        };
        assert_eq!((r, b.black, b.white), (Level::default(), 0, 200));
        dialog.levels.each = false;
        assert_eq!(dialog.levels.value()[2].black, 10);
    }
}
