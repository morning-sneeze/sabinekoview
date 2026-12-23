//! ファイルをドロップできる場所の見せ方。どの画面でも、点線の枠と「受け皿に下向きの矢印」の印で表し、
//! ファイルを重ねている間は、枠を実線にして色を付ける。受け取れないものなら、注意の色にする。

use std::path::{Path, PathBuf};

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

use crate::app::WARN_COLOR;

const CORNER: u8 = 6;
/// ダイアログの中の受け皿の高さ（論理ピクセル）。
const ZONE_HEIGHT: f32 = 36.0;
const ICON_SIZE: f32 = 16.0;
const ICON_GAP: f32 = 8.0;
const FONT_SIZE: f32 = 13.0;
const LARGE_FONT_SIZE: f32 = 16.0;
const DASH: f32 = 5.0;
const PADDING: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// 何も重なっていない。
    Idle,
    /// 重なっているものを受け取れる。
    Accept,
    /// 重なっているものは受け取れない。
    Reject,
}

impl State {
    /// 重なっているもの（無ければ `None`）を、`accepts` で決めて表す。
    pub fn of(hovered: Option<&Path>, accepts: impl FnOnce(&Path) -> bool) -> Self {
        match hovered {
            None => Self::Idle,
            Some(p) if accepts(p) => Self::Accept,
            Some(_) => Self::Reject,
        }
    }

    fn color(self, visuals: &egui::Visuals) -> Color32 {
        match self {
            Self::Idle => Color32::from_gray(160),
            Self::Accept => visuals.selection.bg_fill.gamma_multiply(2.0),
            Self::Reject => WARN_COLOR,
        }
    }
}

/// ウィンドウに重ねられているファイルやフォルダー。
pub fn hovered(ctx: &egui::Context) -> Option<PathBuf> {
    ctx.input(|i| i.raw.hovered_files.iter().find_map(|f| f.path.clone()))
}

/// ダイアログの中の受け皿。幅は `width`、高さはいつも同じ。
pub fn zone(ui: &mut egui::Ui, width: f32, state: State, text: String) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, ZONE_HEIGHT), egui::Sense::hover());
    let color = state.color(ui.visuals());
    outline(ui.painter(), rect.shrink(1.0), state, color);
    let text_color = match state {
        State::Idle => color,
        _ => ui.visuals().strong_text_color(),
    };
    label(
        ui.painter(),
        rect.center(),
        text,
        FONT_SIZE,
        color,
        text_color,
    );
}

/// 画像が無いときの、画面の真ん中の受け皿。
pub fn empty_view(painter: &Painter, area: Rect, text: String, color: Color32) {
    let size = label_size(painter, &text, LARGE_FONT_SIZE) + vec2(4.0, 3.0) * PADDING;
    // 狭いウィンドウでは、枠が切れないように文字だけにする。
    let rect = Rect::from_center_size(area.center(), size);
    if area.contains_rect(rect) {
        outline(painter, rect, State::Idle, color.gamma_multiply(0.6));
    }
    label(painter, area.center(), text, LARGE_FONT_SIZE, color, color);
}

/// ウィンドウに重ねている間、画像の上に出す枠と案内。
pub fn overlay(painter: &Painter, area: Rect, visuals: &egui::Visuals, state: State, text: String) {
    if state == State::Idle {
        return;
    }
    let color = state.color(visuals);
    let area = area.shrink(4.0);
    outline(painter, area, state, color);
    let size = label_size(painter, &text, LARGE_FONT_SIZE) + vec2(2.0, 1.5) * PADDING;
    let rect = Rect::from_center_size(area.center(), size);
    painter.rect(
        rect,
        CornerRadius::same(CORNER),
        visuals.window_fill,
        Stroke::new(1.0, color),
        StrokeKind::Inside,
    );
    let text_color = visuals.strong_text_color();
    label(
        painter,
        rect.center(),
        text,
        LARGE_FONT_SIZE,
        color,
        text_color,
    );
}

fn outline(painter: &Painter, rect: Rect, state: State, color: Color32) {
    if state == State::Idle {
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
            rect.left_top(),
        ];
        painter.extend(Shape::dashed_line(
            &corners,
            Stroke::new(1.0, color),
            DASH,
            DASH,
        ));
    } else {
        painter.rect(
            rect,
            CornerRadius::same(CORNER),
            color.gamma_multiply(0.15),
            Stroke::new(2.0, color),
            StrokeKind::Inside,
        );
    }
}

fn layout(
    painter: &Painter,
    text: &str,
    size: f32,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(size), color)
}

fn label_size(painter: &Painter, text: &str, size: f32) -> egui::Vec2 {
    let text = layout(painter, text, size, Color32::WHITE).size();
    vec2(ICON_SIZE + ICON_GAP + text.x, text.y.max(ICON_SIZE))
}

/// 印と文字を、`center` を中心に並べる。
fn label(painter: &Painter, center: Pos2, text: String, size: f32, icon: Color32, color: Color32) {
    let galley = layout(painter, &text, size, color);
    let left = center.x - (ICON_SIZE + ICON_GAP + galley.size().x) / 2.0;
    draw_icon(painter, pos2(left + ICON_SIZE / 2.0, center.y), icon);
    let at = pos2(
        left + ICON_SIZE + ICON_GAP,
        center.y - galley.size().y / 2.0,
    );
    painter.galley(at, galley, color);
}

/// 受け皿と、下向きの矢印（フォントに無いことがあるので、線で描く）。
fn draw_icon(painter: &Painter, c: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let at = |x: f32, y: f32| c + vec2(x, y) * (ICON_SIZE / 16.0);
    painter.line_segment([at(0.0, -7.0), at(0.0, 2.5)], stroke);
    painter.line(vec![at(-3.5, -1.0), at(0.0, 2.5), at(3.5, -1.0)], stroke);
    painter.line(
        vec![at(-7.0, 2.0), at(-7.0, 6.5), at(7.0, 6.5), at(7.0, 2.0)],
        stroke,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_follows_what_is_held_over() {
        let accepts = |p: &Path| p == Path::new("/a.png");
        assert_eq!(State::of(None, accepts), State::Idle);
        assert_eq!(State::of(Some(Path::new("/a.png")), accepts), State::Accept);
        assert_eq!(State::of(Some(Path::new("/a.txt")), accepts), State::Reject);
    }
}
