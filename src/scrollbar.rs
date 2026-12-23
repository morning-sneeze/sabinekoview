//! スクロールバー（シート No.89）。画像が表示領域より大きい向きにだけ、画像に重ねて出す。

use egui::{Color32, Rect, Sense, Ui, Vec2, pos2, vec2};

/// バーの太さと、つまみの最小の長さ（論理ピクセル）。
pub const THICKNESS: f32 = 10.0;
const MIN_THUMB: f32 = 24.0;

/// つまみの位置と長さ（バーの始まりから）。`content` は画像の長さ、`view` は見えている長さ、
/// `offset` は画像の始まりから見えている範囲の始まりまで。
pub fn thumb(track: f32, content: f32, view: f32, offset: f32) -> (f32, f32) {
    if content <= view || track <= 0.0 {
        return (0.0, track);
    }
    let len = (track * view / content).clamp(MIN_THUMB.min(track), track);
    let room = track - len;
    let max = content - view;
    let start = if max > 0.0 {
        room * (offset / max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (start, len)
}

/// つまみを `drag` だけ動かしたときの、見えている範囲の動き（画像の上の長さ）。
pub fn offset_for_drag(track: f32, content: f32, view: f32, drag: f32) -> f32 {
    let (_, len) = thumb(track, content, view, 0.0);
    let room = track - len;
    if room <= 0.0 {
        return 0.0;
    }
    drag * (content - view) / room
}

/// 縦と横のバーを描いて操作を受ける。戻り値は見えている範囲の動き（画像の上の長さ、
/// 右・下へ動かすと正）。
pub fn show(ui: &mut Ui, area: Rect, image: Rect) -> Vec2 {
    let mut moved = Vec2::ZERO;
    let horizontal = image.width() > area.width() + 0.5;
    let vertical = image.height() > area.height() + 0.5;
    // 両方あるときは、右下の角を空ける。
    let corner = if horizontal && vertical {
        THICKNESS
    } else {
        0.0
    };
    if horizontal {
        let track = Rect::from_min_max(
            pos2(area.left(), area.bottom() - THICKNESS),
            pos2(area.right() - corner, area.bottom()),
        );
        let offset = area.left() - image.left();
        moved.x = bar(
            ui,
            "hscroll",
            track,
            image.width(),
            area.width(),
            offset,
            false,
        );
    }
    if vertical {
        let track = Rect::from_min_max(
            pos2(area.right() - THICKNESS, area.top()),
            pos2(area.right(), area.bottom() - corner),
        );
        let offset = area.top() - image.top();
        moved.y = bar(
            ui,
            "vscroll",
            track,
            image.height(),
            area.height(),
            offset,
            true,
        );
    }
    moved
}

fn bar(
    ui: &mut Ui,
    id: &str,
    track: Rect,
    content: f32,
    view: f32,
    offset: f32,
    vertical: bool,
) -> f32 {
    let along = |v: Vec2| if vertical { v.y } else { v.x };
    let len = along(track.size());
    let (start, thumb_len) = thumb(len, content, view, offset);
    let thumb_rect = if vertical {
        Rect::from_min_size(track.min + vec2(0.0, start), vec2(track.width(), thumb_len))
    } else {
        Rect::from_min_size(
            track.min + vec2(start, 0.0),
            vec2(thumb_len, track.height()),
        )
    };
    let track_resp = ui.interact(track, ui.scope_id().with((id, "track")), Sense::click());
    let thumb_resp = ui.interact(thumb_rect, ui.scope_id().with((id, "thumb")), Sense::drag());
    let active = thumb_resp.dragged() || thumb_resp.hovered() || track_resp.hovered();
    let painter = ui.painter();
    // 画像の上にも出るので、溝とつまみの明暗を反対にする。
    let alpha = if active { 200 } else { 150 };
    let (groove, handle) = match crate::theme::palette().dark {
        true => (
            Color32::from_black_alpha(90),
            Color32::from_white_alpha(alpha),
        ),
        false => (
            Color32::from_white_alpha(150),
            Color32::from_black_alpha(alpha),
        ),
    };
    painter.rect_filled(track, THICKNESS / 2.0, groove);
    painter.rect_filled(thumb_rect.shrink(2.0), THICKNESS / 2.0, handle);
    let mut moved = 0.0;
    if thumb_resp.dragged() {
        moved = offset_for_drag(len, content, view, along(thumb_resp.drag_delta()));
    } else if track_resp.clicked()
        && let Some(p) = track_resp.interact_pointer_pos()
    {
        // つまみの外を押したら、そちらへ1画面ぶん動かす。
        let at = along(p.to_vec2()) - along(track.min.to_vec2());
        moved = if at < start { -view } else { view };
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_follows_offset() {
        // 画像は表示領域の4倍：つまみはバーの4分の1。
        assert_eq!(thumb(400.0, 4000.0, 1000.0, 0.0), (0.0, 100.0));
        assert_eq!(thumb(400.0, 4000.0, 1000.0, 3000.0), (300.0, 100.0));
        assert_eq!(thumb(400.0, 4000.0, 1000.0, 1500.0), (150.0, 100.0));
        // 収まっているときは、バー全体。
        assert_eq!(thumb(400.0, 800.0, 1000.0, 0.0), (0.0, 400.0));
        // とても長い画像でも、つまみは小さくなりすぎない。
        assert_eq!(thumb(400.0, 1e6, 1000.0, 0.0).1, MIN_THUMB);
    }

    #[test]
    fn drag_moves_by_ratio() {
        // つまみを動かせる幅は 300、画像の動ける幅は 3000：10倍で動く。
        assert_eq!(offset_for_drag(400.0, 4000.0, 1000.0, 30.0), 300.0);
    }
}
