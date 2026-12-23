//! ツールバー（シート No.89・No.149）。
//!
//! ボタンの絵はフォントを使わず、線と図形で描く（フォントは同梱しない方針のため）。
//! どの OS でも同じ見た目になり、高 DPI でもぼやけない。

use egui::{Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};

/// ボタンの絵の大きさ（論理ピクセル）。
pub const ICON_SIZE: f32 = 16.0;
pub const ICON_SIZE_LARGE: f32 = 24.0;
/// ボタンの絵のまわりの余白。
const PADDING: f32 = 5.0;
/// 区切りの幅。
const SEPARATOR_WIDTH: f32 = 9.0;

/// ボタンの絵。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    First,
    Prev,
    Next,
    Last,
    ZoomIn,
    ZoomOut,
    OriginalSize,
    FitToWindow,
    ZoomLock,
    Fullscreen,
    Pause,
    Play,
    Slide,
}

/// 並びの1つ：ボタンか区切り。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item<T> {
    Button(Icon, T),
    Separator,
}

/// ボタン1つの幅と高さ。
pub fn button_size(large: bool) -> f32 {
    icon_size(large) + PADDING * 2.0
}

fn icon_size(large: bool) -> f32 {
    if large { ICON_SIZE_LARGE } else { ICON_SIZE }
}

/// 並び全体の幅（間の隙間を含む）。
pub fn width<T>(items: &[Item<T>], large: bool, spacing: f32) -> f32 {
    let w: f32 = items
        .iter()
        .map(|i| match i {
            Item::Button(..) => button_size(large),
            Item::Separator => SEPARATOR_WIDTH,
        })
        .sum();
    w + spacing * items.len().saturating_sub(1) as f32
}

/// ボタンを1つ描く。`on` はオンになっている切り替え（ズーム固定など）。
pub fn button(ui: &mut Ui, icon: Icon, large: bool, on: bool, enabled: bool) -> Response {
    let side = button_size(large);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), sense);
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, on);
        let painter = ui.painter();
        if on || response.hovered() && enabled {
            painter.rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
        }
        if on {
            // 色だけに頼らないよう、下線も付ける。
            let line = rect
                .with_min_y(rect.bottom() - 2.0)
                .shrink2(vec2(side / 4.0, 0.0));
            painter.rect_filled(line, 1.0, crate::theme::palette().accent);
        }
        let color = if enabled || on {
            visuals.fg_stroke.color
        } else {
            ui.visuals().disable(ui.visuals().text_color())
        };
        let inner = Rect::from_center_size(rect.center(), Vec2::splat(icon_size(large)));
        paint(ui, icon, inner, color);
    }
    response
}

/// 区切りを1つ描く。
pub fn separator(ui: &mut Ui, large: bool) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(SEPARATOR_WIDTH, button_size(large)), Sense::hover());
    let x = rect.center().x;
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().line_segment(
        [pos2(x, rect.top() + 4.0), pos2(x, rect.bottom() - 4.0)],
        stroke,
    );
}

/// 絵を `r`（正方形）の中に描く。
fn paint(ui: &Ui, icon: Icon, r: Rect, color: Color32) {
    let p = ui.painter();
    let s = r.width();
    let w = (s / 10.0).max(1.4);
    let stroke = Stroke::new(w, color);
    // 0〜1 の座標を r の中の位置にする。
    let at = |x: f32, y: f32| pos2(r.left() + x * s, r.top() + y * s);
    let tri = |a: Pos2, b: Pos2, c: Pos2| Shape::convex_polygon(vec![a, b, c], color, Stroke::NONE);
    match icon {
        Icon::Prev => {
            p.add(tri(at(0.72, 0.18), at(0.72, 0.82), at(0.28, 0.5)));
        }
        Icon::Next => {
            p.add(tri(at(0.28, 0.18), at(0.28, 0.82), at(0.72, 0.5)));
        }
        Icon::First => {
            p.add(tri(at(0.8, 0.18), at(0.8, 0.82), at(0.36, 0.5)));
            p.line_segment(
                [at(0.24, 0.18), at(0.24, 0.82)],
                Stroke::new(w * 1.3, color),
            );
        }
        Icon::Last => {
            p.add(tri(at(0.2, 0.18), at(0.2, 0.82), at(0.64, 0.5)));
            p.line_segment(
                [at(0.76, 0.18), at(0.76, 0.82)],
                Stroke::new(w * 1.3, color),
            );
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            let c = at(0.42, 0.42);
            p.circle_stroke(c, s * 0.3, stroke);
            p.line_segment([at(0.64, 0.64), at(0.9, 0.9)], Stroke::new(w * 1.4, color));
            p.line_segment([at(0.28, 0.42), at(0.56, 0.42)], stroke);
            if icon == Icon::ZoomIn {
                p.line_segment([at(0.42, 0.28), at(0.42, 0.56)], stroke);
            }
        }
        Icon::OriginalSize => {
            // 「1:1」
            p.line_segment([at(0.22, 0.22), at(0.22, 0.78)], stroke);
            p.line_segment([at(0.78, 0.22), at(0.78, 0.78)], stroke);
            p.line_segment([at(0.13, 0.3), at(0.22, 0.22)], stroke);
            p.line_segment([at(0.69, 0.3), at(0.78, 0.22)], stroke);
            p.circle_filled(at(0.5, 0.38), w * 0.8, color);
            p.circle_filled(at(0.5, 0.64), w * 0.8, color);
        }
        Icon::FitToWindow => {
            // 枠と、四隅へ向かう矢印。
            p.rect_stroke(
                Rect::from_min_max(at(0.1, 0.18), at(0.9, 0.82)),
                1.0,
                stroke,
                egui::StrokeKind::Middle,
            );
            for (x, y, dx, dy) in [
                (0.24, 0.32, 1.0, 1.0),
                (0.76, 0.32, -1.0, 1.0),
                (0.24, 0.68, 1.0, -1.0),
                (0.76, 0.68, -1.0, -1.0),
            ] {
                let a = at(x, y);
                p.line_segment([a, a + vec2(dx, 0.0) * s * 0.14], stroke);
                p.line_segment([a, a + vec2(0.0, dy) * s * 0.14], stroke);
            }
        }
        Icon::ZoomLock => {
            // 南京錠
            p.rect_filled(Rect::from_min_max(at(0.2, 0.46), at(0.8, 0.88)), 2.0, color);
            let c = at(0.5, 0.46);
            let rad = s * 0.2;
            let arc: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / 12.0);
                    pos2(c.x + rad * a.cos(), c.y - s * 0.12 + rad * a.sin())
                })
                .collect();
            p.add(Shape::line(arc, stroke));
            p.line_segment([at(0.3, 0.34), at(0.3, 0.46)], stroke);
            p.line_segment([at(0.7, 0.34), at(0.7, 0.46)], stroke);
        }
        Icon::Fullscreen => {
            let d = 0.26;
            for (x, y, dx, dy) in [
                (0.12, 0.12, 1.0, 1.0),
                (0.88, 0.12, -1.0, 1.0),
                (0.12, 0.88, 1.0, -1.0),
                (0.88, 0.88, -1.0, -1.0),
            ] {
                let a = at(x, y);
                p.line_segment([a, a + vec2(dx * d * s, 0.0)], stroke);
                p.line_segment([a, a + vec2(0.0, dy * d * s)], stroke);
            }
        }
        Icon::Pause => {
            p.rect_filled(Rect::from_min_max(at(0.26, 0.2), at(0.42, 0.8)), 1.0, color);
            p.rect_filled(Rect::from_min_max(at(0.58, 0.2), at(0.74, 0.8)), 1.0, color);
        }
        Icon::Slide => {
            // 画面の中の再生の印。
            p.rect_stroke(
                Rect::from_min_max(at(0.08, 0.16), at(0.92, 0.84)),
                1.0,
                stroke,
                egui::StrokeKind::Middle,
            );
            p.add(tri(at(0.39, 0.32), at(0.39, 0.68), at(0.68, 0.5)));
        }
        Icon::Play => {
            p.add(tri(at(0.3, 0.18), at(0.3, 0.82), at(0.8, 0.5)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_counts_buttons_separators_and_gaps() {
        let items = [
            Item::Button(Icon::Prev, ()),
            Item::Separator,
            Item::Button(Icon::Next, ()),
        ];
        let b = button_size(false);
        assert_eq!(width(&items, false, 2.0), b * 2.0 + SEPARATOR_WIDTH + 4.0);
        assert!(width(&items, true, 2.0) > width(&items, false, 2.0));
    }
}
