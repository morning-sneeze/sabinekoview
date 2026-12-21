//! 表示の倍率と位置の計算（描画から切り離してテストできるようにする）。

use egui::{Rect, Vec2, vec2};
use serde::{Deserialize, Serialize};

/// 表示オプション（MassiGraの「表示オプション」のうち段階1で入れるもの）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DisplayMode {
    /// 画像をウィンドウに合わせる（拡大も縮小もする）。
    FitWindow,
    /// 大きい画像だけウィンドウに合わせる（縮小だけ）。
    FitLargeOnly,
    /// そのままのサイズ。
    Original,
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
pub fn fit_scale(image: Vec2, area: Vec2, mode: DisplayMode) -> f32 {
    if image.x <= 0.0 || image.y <= 0.0 || area.x <= 0.0 || area.y <= 0.0 {
        return 1.0;
    }
    let fit = (area.x / image.x).min(area.y / image.y);
    match mode {
        DisplayMode::FitWindow => fit,
        DisplayMode::FitLargeOnly => fit.min(1.0),
        DisplayMode::Original => 1.0,
    }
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
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ViewState {
    /// 手動で決めた倍率。None なら表示モードの倍率。
    pub manual_zoom: Option<f32>,
    /// 画像の中心が表示領域の中心からどれだけずれているか（画面上のピクセル）。
    pub pan: Vec2,
}

impl ViewState {
    pub fn scale(&self, image: Vec2, area: Vec2, mode: DisplayMode) -> f32 {
        self.manual_zoom
            .unwrap_or_else(|| fit_scale(image, area, mode))
            .clamp(MIN_ZOOM, MAX_ZOOM)
    }

    /// 画像を描く位置。表示領域より小さい向きは中央に置き、大きい向きは端がはみ出さないようにする。
    pub fn image_rect(&mut self, image: Vec2, area: Rect, mode: DisplayMode) -> Rect {
        let scale = self.scale(image, area.size(), mode);
        let size = image * scale;
        self.pan = clamp_pan(self.pan, size, area.size());
        Rect::from_center_size(area.center() + self.pan, size)
    }

    /// `anchor`（表示領域の中心からの位置）を動かさずに倍率を変える。
    pub fn zoom_to(
        &mut self,
        new_scale: f32,
        anchor: Vec2,
        image: Vec2,
        area: Rect,
        mode: DisplayMode,
    ) {
        let old = self.scale(image, area.size(), mode);
        let new = new_scale.clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan = anchor - (anchor - self.pan) * (new / old);
        self.manual_zoom = Some(new);
        self.pan = clamp_pan(self.pan, image * new, area.size());
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

fn clamp_pan(pan: Vec2, size: Vec2, area: Vec2) -> Vec2 {
    let limit = |s: f32, a: f32| ((s - a) / 2.0).max(0.0);
    let lx = limit(size.x, area.x);
    let ly = limit(size.y, area.y);
    vec2(pan.x.clamp(-lx, lx), pan.y.clamp(-ly, ly))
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
    use egui::pos2;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    #[test]
    fn fit_modes() {
        let area = vec2(800.0, 600.0);
        let big = vec2(1600.0, 900.0);
        let small = vec2(200.0, 100.0);
        assert_eq!(fit_scale(big, area, DisplayMode::FitWindow), 0.5);
        assert_eq!(fit_scale(big, area, DisplayMode::FitLargeOnly), 0.5);
        assert_eq!(fit_scale(small, area, DisplayMode::FitWindow), 4.0);
        assert_eq!(fit_scale(small, area, DisplayMode::FitLargeOnly), 1.0);
        assert_eq!(fit_scale(big, area, DisplayMode::Original), 1.0);
        assert_eq!(fit_scale(vec2(0.0, 0.0), area, DisplayMode::FitWindow), 1.0);
    }

    #[test]
    fn zoom_steps() {
        assert_eq!(zoom_step(1.0, true), 1.25);
        assert_eq!(zoom_step(1.0, false), 0.75);
        assert_eq!(zoom_step(0.9, true), 1.0);
        assert_eq!(zoom_step(0.9, false), 0.75);
        assert_eq!(zoom_step(MAX_ZOOM, true), MAX_ZOOM);
        assert_eq!(zoom_step(MIN_ZOOM, false), MIN_ZOOM);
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
            DisplayMode::Original,
        );
        assert_eq!(r, rect(350.0, 275.0, 450.0, 325.0));
        assert_eq!(v.pan, Vec2::ZERO);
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
            DisplayMode::Original,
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
        let r0 = v.image_rect(img, area, DisplayMode::Original);
        let p_img = (area.center() + anchor - r0.min) / 1.0;
        v.zoom_to(2.0, anchor, img, area, DisplayMode::Original);
        let r1 = v.image_rect(img, area, DisplayMode::Original);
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
}
