//! 表示の倍率と位置の計算（描画から切り離してテストできるようにする）。

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

/// 表示オプション（シート No.90）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DisplayMode {
    /// ウィンドウを画像に合わせる（画像はそのままのサイズ、ウィンドウの大きさを変える）。
    WindowToImage,
    /// 画像をウィンドウに合わせる（拡大も縮小もする）。
    /// 「デスクトップに合わせる」は対応しない（2026-12-21決定）。試しの版で保存された設定はこれに読み替える。
    #[serde(alias = "fit-desktop")]
    FitWindow,
    /// 大きい画像だけウィンドウに合わせる（縮小だけ）。
    #[serde(alias = "fit-large-desktop")]
    FitLargeOnly,
    /// そのままのサイズ。
    Original,
}

impl DisplayMode {
    pub const ALL: [(DisplayMode, &'static str); 4] = [
        (DisplayMode::WindowToImage, "menu-view-window-to-image"),
        (DisplayMode::FitWindow, "menu-view-fit-window"),
        (DisplayMode::FitLargeOnly, "menu-view-fit-large-only"),
        (DisplayMode::Original, "menu-view-original"),
    ];

    /// ウィンドウの大きさを画像に合わせて変えるモードか。
    pub fn resizes_window(self) -> bool {
        self == DisplayMode::WindowToImage
    }
}

/// フィットオプション（シート No.91）：合わせるときに、どの辺を基準にするか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FitOption {
    /// ウィンドウ内に収める。
    Inside,
    /// 幅に合わせる。
    Width,
    /// 高さに合わせる。
    Height,
    /// 幅か高さのどちらかに合わせる（隙間ができないよう、はみ出す側はスクロールで見る）。
    Either,
}

impl FitOption {
    pub const ALL: [(FitOption, &'static str); 4] = [
        (FitOption::Inside, "menu-fit-inside"),
        (FitOption::Width, "menu-fit-width"),
        (FitOption::Height, "menu-fit-height"),
        (FitOption::Either, "menu-fit-either"),
    ];

    fn scale(self, image: Vec2, area: Vec2) -> f32 {
        let (sx, sy) = (area.x / image.x, area.y / image.y);
        match self {
            FitOption::Inside => sx.min(sy),
            FitOption::Width => sx,
            FitOption::Height => sy,
            FitOption::Either => sx.max(sy),
        }
    }
}

/// 回転オプション（シート No.92）：表示するときに画像を回す。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RotateOption {
    #[default]
    None,
    Left,
    Right,
    PortraitLeft,
    PortraitRight,
    LandscapeLeft,
    LandscapeRight,
    Half,
}

impl RotateOption {
    pub const ALL: [(RotateOption, &'static str); 8] = [
        (RotateOption::None, "menu-rotate-none"),
        (RotateOption::Left, "menu-rotate-left"),
        (RotateOption::Right, "menu-rotate-right"),
        (RotateOption::PortraitLeft, "menu-rotate-portrait-left"),
        (RotateOption::PortraitRight, "menu-rotate-portrait-right"),
        (RotateOption::LandscapeLeft, "menu-rotate-landscape-left"),
        (RotateOption::LandscapeRight, "menu-rotate-landscape-right"),
        (RotateOption::Half, "menu-rotate-half"),
    ];

    /// 時計回りに何回 90° 回すか（0〜3）。正方形は縦長にも横長にも数えない。
    pub fn quarter_turns(self, width: u32, height: u32) -> u8 {
        let portrait = height > width;
        let landscape = width > height;
        match self {
            RotateOption::None => 0,
            RotateOption::Right => 1,
            RotateOption::Half => 2,
            RotateOption::Left => 3,
            RotateOption::PortraitRight if portrait => 1,
            RotateOption::PortraitLeft if portrait => 3,
            RotateOption::LandscapeRight if landscape => 1,
            RotateOption::LandscapeLeft if landscape => 3,
            _ => 0,
        }
    }
}

/// 倍率と置き方を決める条件。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub mode: DisplayMode,
    pub option: FitOption,
    /// ウィンドウ（デスクトップ）に合わせるときの拡大の上限（倍率）。None なら上限なし。
    pub max_enlarge: Option<f32>,
    /// 画像を中央に置く。外すと左上に寄せる。
    pub center: bool,
    /// 右から左に読む。はみ出すときは、右の端から見せる。
    pub right_to_left: bool,
    /// 倍率を、描く場所ではなくこの大きさに合わせて決める（2枚並べるときに、1枚で見ていた倍率を保つ）。
    pub scale_area: Option<Vec2>,
}

impl Fit {
    /// テスト用：そのほかは既定の条件。
    #[cfg(test)]
    pub fn mode(mode: DisplayMode) -> Self {
        Fit {
            mode,
            option: FitOption::Inside,
            max_enlarge: None,
            center: true,
            right_to_left: false,
            scale_area: None,
        }
    }
}

/// ズームの段階（倍率）。
pub const ZOOM_STEPS: &[f32] = &[
    0.01,
    0.02,
    0.03,
    0.05,
    0.0625,
    1.0 / 12.0,
    0.1,
    0.125,
    1.0 / 6.0,
    0.2,
    0.25,
    1.0 / 3.0,
    0.5,
    2.0 / 3.0,
    0.75,
    1.0,
    1.25,
    1.5,
    2.0,
    3.0,
    4.0,
    5.0,
    6.0,
    8.0,
    10.0,
    12.0,
    16.0,
    20.0,
    24.0,
    32.0,
];

pub const MIN_ZOOM: f32 = 0.01;
pub const MAX_ZOOM: f32 = 32.0;

/// 表示モードでの倍率。
pub fn fit_scale(image: Vec2, area: Vec2, fit: &Fit) -> f32 {
    let area = fit.scale_area.unwrap_or(area);
    if image.x <= 0.0 || image.y <= 0.0 || area.x <= 0.0 || area.y <= 0.0 {
        return 1.0;
    }
    let s = fit.option.scale(image, area);
    let s = match fit.mode {
        DisplayMode::FitWindow => s,
        DisplayMode::FitLargeOnly => s.min(1.0),
        DisplayMode::WindowToImage | DisplayMode::Original => 1.0,
    };
    match fit.max_enlarge {
        Some(max) if s > 1.0 => s.min(max.max(1.0)),
        _ => s,
    }
}

/// 一定の刻みで、今の倍率から1段階上（下）の倍率。`below` と `above` は 100% 未満と
/// 100% 以上での刻み（% ポイント）。100% をまたぐときは、いったん 100% で止める。
pub fn zoom_step_fixed(current: f32, up: bool, below: u32, above: u32) -> f32 {
    let p = current * 100.0;
    let step = |at_or_above: bool| (if at_or_above { above } else { below }).max(1) as f32;
    let next = if up {
        let n = p + step(p >= 99.95);
        if p < 99.95 && n > 100.0 { 100.0 } else { n }
    } else {
        let n = p - step(p > 100.05);
        if p > 100.05 && n < 100.0 { 100.0 } else { n }
    };
    (next / 100.0).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// 今の倍率から1段階上（下）の倍率。
pub fn zoom_step(current: f32, up: bool) -> f32 {
    let next = if up {
        ZOOM_STEPS.iter().copied().find(|&z| z > current * 1.001)
    } else {
        ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&z| z < current * 0.999)
    };
    next.unwrap_or(if up { MAX_ZOOM } else { MIN_ZOOM })
}

/// 表示の状態：手動の倍率（無ければ表示モードに従う）と、スクロール位置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewState {
    /// 手動で決めた倍率。None なら表示モードの倍率。
    pub manual_zoom: Option<f32>,
    /// 画像の中心が表示領域の中心からどれだけずれているか（画面上のピクセル）。
    pub pan: Vec2,
    /// まだ描いていない。次に描くとき、画像の最初の部分から見せる。
    at_start: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            manual_zoom: None,
            pan: Vec2::ZERO,
            at_start: true,
        }
    }
}

impl ViewState {
    pub fn scale(&self, image: Vec2, area: Vec2, fit: &Fit) -> f32 {
        self.manual_zoom
            .unwrap_or_else(|| fit_scale(image, area, fit))
            .clamp(MIN_ZOOM, MAX_ZOOM)
    }

    /// 画像を描く位置。表示領域より小さい向きは中央（または左上）に置き、
    /// 大きい向きは端がはみ出さないようにする。
    pub fn image_rect(&mut self, image: Vec2, area: Rect, fit: &Fit) -> Rect {
        let scale = self.scale(image, area.size(), fit);
        let size = image * scale;
        if self.at_start {
            if !fit.center {
                // はみ出す向きは、左上の端から見せる。
                self.pan = vec2(f32::INFINITY, f32::INFINITY);
            }
            if fit.right_to_left {
                self.pan.x = f32::NEG_INFINITY;
            }
        }
        self.at_start = false;
        self.pan = clamp_pan(self.pan, size, area.size());
        let mut rect = Rect::from_center_size(area.center() + self.pan, size);
        if !fit.center {
            // 収まる向きは左上に寄せる。
            if size.x <= area.width() {
                rect = rect.translate(vec2(area.left() - rect.left(), 0.0));
            }
            if size.y <= area.height() {
                rect = rect.translate(vec2(0.0, area.top() - rect.top()));
            }
        }
        rect
    }

    /// `anchor`（表示領域の中心からの位置）を動かさずに倍率を変える。
    pub fn zoom_to(&mut self, new_scale: f32, anchor: Vec2, image: Vec2, area: Rect, fit: &Fit) {
        let old = self.scale(image, area.size(), fit);
        let new = new_scale.clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan = anchor - (anchor - self.pan) * (new / old);
        self.manual_zoom = Some(new);
        self.pan = clamp_pan(self.pan, image * new, area.size());
        self.at_start = false;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// 画像を替えたとき：ズーム固定なら倍率は残し、位置は最初に戻す。
    pub fn reset_keep_zoom(&mut self) {
        let zoom = self.manual_zoom;
        self.reset();
        self.manual_zoom = zoom;
    }
}

/// ホバースクロール：カーソルの位置 `at` に対応する部分が見えるように、画像の位置を決める。
/// `margin` は表示領域の端の余白（割合）で、そこでは端まで見せる。スクロールできる量が少なくて
/// 動きが `min_ratio` 倍より遅くなる向きは、カーソルの動いた分 `moved` の `min_ratio` 倍だけ動かす。
pub fn hover_pan(
    pan: Vec2,
    at: Pos2,
    moved: Vec2,
    size: Vec2,
    area: Rect,
    margin: f32,
    min_ratio: f32,
) -> Vec2 {
    let axis = |pan: f32, at: f32, moved: f32, size: f32, start: f32, len: f32| {
        let over = size - len;
        if over <= 0.0 {
            return pan;
        }
        let usable = (len * (1.0 - margin * 2.0)).max(1.0);
        if over / usable < min_ratio {
            return pan - moved * min_ratio;
        }
        let t = ((at - start - (len - usable) / 2.0) / usable).clamp(0.0, 1.0);
        over * (0.5 - t)
    };
    vec2(
        axis(pan.x, at.x, moved.x, size.x, area.left(), area.width()),
        axis(pan.y, at.y, moved.y, size.y, area.top(), area.height()),
    )
}

fn clamp_pan(pan: Vec2, size: Vec2, area: Vec2) -> Vec2 {
    let limit = |s: f32, a: f32| ((s - a) / 2.0).max(0.0);
    let lx = limit(size.x, area.x);
    let ly = limit(size.y, area.y);
    vec2(pan.x.clamp(-lx, lx), pan.y.clamp(-ly, ly))
}

/// 大きさを変えたウィンドウが画面からはみ出さない位置（左上）。動かす必要が無ければ None。
/// egui からはモニターの位置が分からないので、同じ大きさのモニターが並んでいるとみなして
/// 今の位置からモニターの範囲を推し量る（OSの作業領域を使う補正は、ウィンドウ位置の保存と一緒に入れる）。
pub fn keep_on_screen(outer_min: Pos2, new_size: Vec2, monitor: Vec2) -> Option<Pos2> {
    if monitor.x <= 0.0 || monitor.y <= 0.0 {
        return None;
    }
    let origin = pos2(
        (outer_min.x / monitor.x).floor() * monitor.x,
        (outer_min.y / monitor.y).floor() * monitor.y,
    );
    let max = origin + (monitor - new_size).max(Vec2::ZERO);
    let p = pos2(
        outer_min.x.clamp(origin.x, max.x),
        outer_min.y.clamp(origin.y, max.y),
    );
    ((p - outer_min).length() > 0.5).then_some(p)
}

/// 表示用の縮小画像の段（0 が原寸、1 が 1/2 …）のうち、倍率 `scale` で描くのに使う段。
/// 描く大きさ以上の解像度を持つ段のうち一番小さいものを選ぶ。
pub fn pick_level(scale: f32, base_level: usize, levels: usize) -> usize {
    if levels == 0 {
        return 0;
    }
    let ideal = if scale >= 1.0 {
        0
    } else {
        (1.0 / scale).log2().floor().max(0.0) as usize
    };
    ideal.clamp(base_level, levels - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    #[test]
    fn fit_modes() {
        let area = vec2(800.0, 600.0);
        let big = vec2(1600.0, 900.0);
        let small = vec2(200.0, 100.0);
        assert_eq!(
            fit_scale(big, area, &Fit::mode(DisplayMode::FitWindow)),
            0.5
        );
        assert_eq!(
            fit_scale(big, area, &Fit::mode(DisplayMode::FitLargeOnly)),
            0.5
        );
        assert_eq!(
            fit_scale(small, area, &Fit::mode(DisplayMode::FitWindow)),
            4.0
        );
        assert_eq!(
            fit_scale(small, area, &Fit::mode(DisplayMode::FitLargeOnly)),
            1.0
        );
        assert_eq!(fit_scale(big, area, &Fit::mode(DisplayMode::Original)), 1.0);
        assert_eq!(
            fit_scale(vec2(0.0, 0.0), area, &Fit::mode(DisplayMode::FitWindow)),
            1.0
        );
    }

    #[test]
    fn side_by_side_keeps_scale_and_center() {
        let image = vec2(1600.0, 1200.0);
        let (whole, half) = (rect(0.0, 0.0, 800.0, 600.0), rect(400.0, 0.0, 800.0, 600.0));
        let one = Fit::mode(DisplayMode::FitWindow);
        let two = Fit {
            scale_area: Some(whole.size()),
            ..one
        };
        // 1枚で見ていた倍率のまま、画像の中央を半分の場所の中央に置く。
        let mut v = ViewState::default();
        assert_eq!(v.image_rect(image, whole, &one), whole);
        assert_eq!(
            v.image_rect(image, half, &two),
            rect(200.0, 0.0, 1000.0, 600.0)
        );
        // はみ出した分は端までスクロールでき、1枚に戻すと元の位置に収まる。
        v.pan.x = 1000.0;
        assert_eq!(v.image_rect(image, half, &two).left(), half.left());
        assert_eq!(v.image_rect(image, whole, &one), whole);
        // 拡大して見ていた位置は、並べて戻しても変わらない。
        v.zoom_to(2.0, Vec2::ZERO, image, whole, &one);
        v.pan = vec2(300.0, -200.0);
        let before = v;
        v.image_rect(image, half, &two);
        v.image_rect(image, whole, &one);
        assert_eq!(v, before);
    }

    #[test]
    fn zoom_steps() {
        assert_eq!(zoom_step(1.0, true), 1.25);
        assert_eq!(zoom_step(1.0, false), 0.75);
        assert_eq!(zoom_step(0.9, true), 1.0);
        assert_eq!(zoom_step(0.9, false), 0.75);
        assert_eq!(zoom_step(MAX_ZOOM, true), MAX_ZOOM);
        assert_eq!(zoom_step(MIN_ZOOM, false), MIN_ZOOM);
        // 一定の刻み：100% 未満は 10、以上は 25。100% をまたぐときは 100% で止める。
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(near(zoom_step_fixed(1.0, true, 10, 25), 1.25));
        assert!(near(zoom_step_fixed(1.0, false, 10, 25), 0.9));
        assert!(near(zoom_step_fixed(0.95, true, 10, 25), 1.0));
        assert!(near(zoom_step_fixed(1.1, false, 10, 25), 1.0));
        assert!(near(zoom_step_fixed(0.5, false, 10, 25), 0.4));
        assert!(ZOOM_STEPS.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn small_image_is_centered() {
        let mut v = ViewState {
            pan: vec2(50.0, 50.0),
            ..Default::default()
        };
        let r = v.image_rect(
            vec2(100.0, 50.0),
            rect(0.0, 0.0, 800.0, 600.0),
            &Fit::mode(DisplayMode::Original),
        );
        assert_eq!(r, rect(350.0, 275.0, 450.0, 325.0));
        assert_eq!(v.pan, Vec2::ZERO);
    }

    #[test]
    fn hover_shows_the_part_under_the_cursor() {
        let area = rect(0.0, 0.0, 100.0, 100.0);
        let size = vec2(300.0, 50.0);
        let pan = |x: f32, margin: f32| {
            hover_pan(
                Vec2::ZERO,
                pos2(x, 10.0),
                Vec2::ZERO,
                size,
                area,
                margin,
                0.0,
            )
        };
        assert_eq!(pan(0.0, 0.0), vec2(100.0, 0.0));
        assert_eq!(pan(50.0, 0.0), Vec2::ZERO);
        assert_eq!(pan(100.0, 0.0), vec2(-100.0, 0.0));
        // 余白の中では、端まで見せる。
        assert_eq!(pan(10.0, 0.1), vec2(100.0, 0.0));
        // スクロールできる量が少ないときは、動いた分だけ動かす。
        let small = hover_pan(
            vec2(3.0, 0.0),
            pos2(60.0, 0.0),
            vec2(2.0, 0.0),
            vec2(110.0, 50.0),
            area,
            0.0,
            1.0,
        );
        assert_eq!(small, vec2(1.0, 0.0));
    }

    #[test]
    fn right_to_left_starts_at_the_right_end() {
        let mut fit = Fit::mode(DisplayMode::Original);
        fit.right_to_left = true;
        let area = rect(0.0, 0.0, 800.0, 600.0);
        let mut v = ViewState::default();
        let r = v.image_rect(vec2(2000.0, 600.0), area, &fit);
        assert_eq!(r.max.x, 800.0);
        // 動かしたあとは、その位置のまま。
        v.pan.x = 0.0;
        assert_eq!(v.image_rect(vec2(2000.0, 600.0), area, &fit).min.x, -600.0);
    }

    #[test]
    fn large_image_pan_is_clamped() {
        let mut v = ViewState {
            pan: vec2(10_000.0, -10_000.0),
            ..Default::default()
        };
        let r = v.image_rect(
            vec2(1000.0, 1000.0),
            rect(0.0, 0.0, 800.0, 600.0),
            &Fit::mode(DisplayMode::Original),
        );
        // 左端・下端が表示領域の端にそろう。
        assert_eq!(r.min.x, 0.0);
        assert_eq!(r.max.y, 600.0);
    }

    #[test]
    fn zoom_keeps_anchor_point() {
        let area = rect(0.0, 0.0, 800.0, 600.0);
        let img = vec2(1000.0, 1000.0);
        let mut v = ViewState {
            manual_zoom: Some(1.0),
            ..Default::default()
        };
        let anchor = vec2(100.0, 50.0);
        let r0 = v.image_rect(img, area, &Fit::mode(DisplayMode::Original));
        let p_img = (area.center() + anchor - r0.min) / 1.0;
        v.zoom_to(2.0, anchor, img, area, &Fit::mode(DisplayMode::Original));
        let r1 = v.image_rect(img, area, &Fit::mode(DisplayMode::Original));
        let p_screen = r1.min + p_img * 2.0;
        assert!((p_screen - (area.center() + anchor)).length() < 0.01);
    }

    #[test]
    fn levels() {
        assert_eq!(pick_level(1.0, 0, 5), 0);
        assert_eq!(pick_level(2.0, 0, 5), 0);
        assert_eq!(pick_level(0.6, 0, 5), 0);
        assert_eq!(pick_level(0.5, 0, 5), 1);
        assert_eq!(pick_level(0.3, 0, 5), 1);
        assert_eq!(pick_level(0.25, 0, 5), 2);
        assert_eq!(pick_level(0.001, 0, 5), 4);
        assert_eq!(
            pick_level(1.0, 2, 5),
            2,
            "原寸がテクスチャの上限を超える場合"
        );
        assert_eq!(pick_level(1.0, 0, 0), 0);
    }

    #[test]
    fn fit_options() {
        let area = vec2(800.0, 600.0);
        let img = vec2(1600.0, 600.0);
        let mut f = Fit::mode(DisplayMode::FitWindow);
        f.option = FitOption::Width;
        assert_eq!(fit_scale(img, area, &f), 0.5);
        f.option = FitOption::Height;
        assert_eq!(fit_scale(img, area, &f), 1.0);
        f.option = FitOption::Either;
        assert_eq!(fit_scale(img, area, &f), 1.0, "隙間ができない側");
        f.option = FitOption::Inside;
        assert_eq!(fit_scale(img, area, &f), 0.5);

        // ウィンドウを画像に合わせるときは、画像はそのままのサイズ。
        let d = Fit::mode(DisplayMode::WindowToImage);
        assert_eq!(fit_scale(vec2(3200.0, 1200.0), area, &d), 1.0);
    }

    #[test]
    fn max_enlarge_limits_only_enlarging() {
        let mut f = Fit::mode(DisplayMode::FitWindow);
        f.max_enlarge = Some(2.0);
        let area = vec2(800.0, 600.0);
        assert_eq!(fit_scale(vec2(100.0, 100.0), area, &f), 2.0);
        assert_eq!(fit_scale(vec2(1600.0, 1200.0), area, &f), 0.5);
    }

    #[test]
    fn top_left_alignment() {
        let mut f = Fit::mode(DisplayMode::Original);
        f.center = false;
        let area = rect(0.0, 0.0, 800.0, 600.0);
        let mut v = ViewState::default();
        let r = v.image_rect(vec2(100.0, 50.0), area, &f);
        assert_eq!(r, rect(0.0, 0.0, 100.0, 50.0));
        // 大きい画像は左上の端から見せ、そのあとはスクロールできる。
        let mut v = ViewState::default();
        let r = v.image_rect(vec2(1000.0, 1000.0), area, &f);
        assert_eq!(r.min, pos2(0.0, 0.0));
        v.pan -= vec2(50.0, 50.0);
        let r = v.image_rect(vec2(1000.0, 1000.0), area, &f);
        assert_eq!(r.min, pos2(-50.0, -50.0));
    }

    #[test]
    fn rotate_options() {
        use RotateOption::*;
        assert_eq!(None.quarter_turns(4, 3), 0);
        assert_eq!(Right.quarter_turns(4, 3), 1);
        assert_eq!(Left.quarter_turns(4, 3), 3);
        assert_eq!(Half.quarter_turns(4, 3), 2);
        assert_eq!(PortraitLeft.quarter_turns(3, 4), 3);
        assert_eq!(PortraitLeft.quarter_turns(4, 3), 0);
        assert_eq!(LandscapeRight.quarter_turns(4, 3), 1);
        assert_eq!(LandscapeRight.quarter_turns(3, 4), 0);
        assert_eq!(PortraitRight.quarter_turns(4, 4), 0, "正方形は回さない");
    }

    #[test]
    fn window_is_kept_on_screen() {
        let m = vec2(1920.0, 1080.0);
        assert_eq!(
            keep_on_screen(pos2(100.0, 100.0), vec2(800.0, 600.0), m),
            None
        );
        assert_eq!(
            keep_on_screen(pos2(300.0, 100.0), vec2(1800.0, 1000.0), m),
            Some(pos2(120.0, 80.0))
        );
        // 右のモニターの上でも、そのモニターの中に収める。
        assert_eq!(
            keep_on_screen(pos2(2200.0, 100.0), vec2(1800.0, 1000.0), m),
            Some(pos2(2040.0, 80.0))
        );
    }

    #[test]
    fn removed_desktop_modes_are_read_as_window_modes() {
        #[derive(serde::Deserialize)]
        struct S {
            m: DisplayMode,
        }
        let m = |v: &str| toml::from_str::<S>(&format!("m = \"{v}\"")).unwrap().m;
        assert_eq!(m("fit-desktop"), DisplayMode::FitWindow);
        assert_eq!(m("fit-large-desktop"), DisplayMode::FitLargeOnly);
        assert_eq!(m("window-to-image"), DisplayMode::WindowToImage);
    }
}
