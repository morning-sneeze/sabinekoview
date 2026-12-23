//! 色の調整などを決めている間に、変更前と変更後を見比べる（シート No.225）。
//!
//! 変更前は表示中の画像、変更後は `Partial` を描き分けるだけなので、仕切り線を動かしても計算し直さない。
//! 2枚並べるときは、変更後を出す右半分を、いつもの表示領域として扱う（倍率は、1枚で見ていたときのまま）。左半分は、その写しになる。

use egui::Align2;

use super::*;
use crate::adjust_dialogs::Compare;

/// 2枚の間を空ける幅（論理ピクセル）。
const GAP: f32 = 4.0;
/// 仕切り線の太さと、つかめる幅。
const LINE: f32 = 2.0;
const GRIP: f32 = 12.0;
const KNOB: f32 = 9.0;

/// 2枚並べるときの、右半分（変更後）と、そこから左半分までの幅。
pub fn right_pane(area: Rect, ppp: f32) -> (Rect, f32) {
    let px = |v: f32| (v * ppp).round();
    let gap = px(GAP);
    // 画面の画素にそろえて、左と右がまったく同じ描き方になるようにする。
    let width = ((px(area.max.x) - px(area.min.x) - gap) / 2.0)
        .floor()
        .max(1.0);
    let left = px(area.max.x) - width;
    let right = Rect::from_min_max(pos2(left / ppp, area.min.y), area.max);
    (right, (width + gap) / ppp)
}

impl SabiApp {
    /// 2枚並べているとき、カーソルが左の画像の上なら、右の画像の同じ所までの幅。
    pub(super) fn pane_shift(&self, at: egui::Pos2) -> Vec2 {
        match self.pane {
            Some(width) if at.x < self.image_area.left() => vec2(width, 0.0),
            _ => Vec2::ZERO,
        }
    }

    /// 変更前の画像の上か（ステータスバーに出す色のため）。
    pub(super) fn is_on_before(&self, at: egui::Pos2) -> bool {
        match self.adjusting.compare() {
            Compare::None => false,
            Compare::Line => at.x < self.divider_x(),
            Compare::Side => at.x < self.image_area.left(),
        }
    }

    /// 仕切り線の位置。
    fn divider_x(&self) -> f32 {
        let area = self.view_area;
        area.left() + area.width() * self.adjusting.divider.unwrap_or(0.5)
    }

    /// 仕切り線の動かせるところ。画像が見えていなければ None。
    fn divider(&self, image: Rect) -> Option<Rect> {
        let seen = image.intersect(self.view_area);
        seen.is_positive().then(|| {
            let x = self.divider_x();
            Rect::from_min_max(pos2(x, seen.top()), pos2(x, seen.bottom()))
        })
    }

    /// 指が仕切り線の上に置かれたか（ファイルの移動にしない）。
    pub(super) fn is_on_divider(&self, at: egui::Pos2) -> bool {
        self.adjusting.compare() == Compare::Line && (at.x - self.divider_x()).abs() <= GRIP
    }

    /// 見比べ方に合わせて、画像を描く。`rect` は、変更後の画像の場所。
    pub(super) fn draw_compared(&mut self, ui: &egui::Ui, rect: Rect) {
        let ctx = ui.ctx();
        let ppp = ctx.pixels_per_point();
        let area = self.image_area;
        let compare = self.adjusting.compare();
        let (after, before) = match compare {
            Compare::None => (area, None),
            Compare::Line => {
                let x = (self.divider_x() * ppp).round() / ppp;
                let x = x.clamp(area.left(), area.right());
                let left = Rect::from_min_max(area.min, pos2(x, area.bottom()));
                let right = Rect::from_min_max(pos2(x, area.top()), area.max);
                (right, Some((left, Vec2::ZERO)))
            }
            Compare::Side => {
                let shift = vec2(self.pane.unwrap_or_default(), 0.0);
                (area, Some((area.translate(-shift), -shift)))
            }
        };
        if let Some((clip, shift)) = before {
            let painter = ui.painter_at(clip);
            self.draw_checker(ctx, &painter, rect.translate(shift));
            if !self.draw_partial(ctx, &painter, rect, shift, true) {
                self.draw_plain(ctx, &painter, rect, shift);
            }
            if compare == Compare::Side {
                self.draw_selection(&painter, rect.translate(shift));
            }
        }
        let painter = ui.painter_at(after);
        self.draw_checker(ctx, &painter, rect);
        if !self.draw_partial(ctx, &painter, rect, Vec2::ZERO, false) {
            self.draw_plain(ctx, &painter, rect, Vec2::ZERO);
        }
        match compare {
            Compare::Line => self.draw_selection(&ui.painter_at(area), rect),
            _ => self.draw_selection(&painter, rect),
        }
    }

    /// 表示中の画像を、`rect` から `shift` ずらした所に描く。
    fn draw_plain(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: Rect, by: Vec2) {
        let area = self.image_area;
        if !self.draw_scaled(ctx, painter, rect, area, by)
            && let Some(img) = &self.image
        {
            draw_level(painter, img, rect.translate(by), ctx.pixels_per_point());
        }
    }

    /// 調整の画面を出している間、加工した（`before` なら、止めておいた変更前の）画像を描く。
    /// 表示中の画像を描けばよければ、何もせず false を返す。
    fn draw_partial(
        &self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: Rect,
        by: Vec2,
        before: bool,
    ) -> bool {
        let partial = match before {
            true => self.adjusting.still(),
            false => self.adjusting.after(),
        };
        let Some(partial) = partial else { return false };
        let rect = rect.translate(by);
        let p = &partial.scaled.key.params;
        let ppp = ctx.pixels_per_point();
        let size = rect.size() * ppp;
        let fits = (size.x.round(), size.y.round()) == (p.dst_width as f32, p.dst_height as f32);
        if let Some(under) = &partial.under {
            painter.image(under.id(), rect, WHOLE, Color32::WHITE);
        }
        if fits {
            draw_region(painter, &partial.scaled, rect, ppp);
        } else {
            // 倍率が変わったばかりなら、できるまで、前の倍率のものを伸び縮みさせて出す。
            let r = p.region;
            let scale = vec2(
                rect.width() / p.dst_width as f32,
                rect.height() / p.dst_height as f32,
            );
            let at = Rect::from_min_size(
                rect.min + vec2(r.x as f32, r.y as f32) * scale,
                vec2(r.width as f32, r.height as f32) * scale,
            );
            painter.image(partial.scaled.texture.id(), at, WHOLE, Color32::WHITE);
        }
        true
    }

    /// 仕切り線と、どちらが変更前かの文字を出す。線はドラッグで動かせる。
    pub(super) fn compare_marks(&mut self, ui: &egui::Ui, rect: Rect) {
        let compare = self.adjusting.compare();
        let (left, right) = match compare {
            Compare::None => return,
            Compare::Line => {
                let Some(line) = self.divider(rect) else {
                    return;
                };
                let id = ui.scope_id().with("compare-divider");
                let grip = line.expand2(vec2(GRIP / 2.0, 0.0));
                let r = ui.interact(grip, id, Sense::drag());
                if r.hovered() || r.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                if r.is_pointer_button_down_on() && self.menu_was_open {
                    egui::Popup::close_all(ui.ctx());
                }
                let area = self.view_area;
                if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged()) {
                    // 端まで動かしても、つかみ直せるように残す。
                    let x = at.x.clamp(area.left() + GRIP, area.right() - GRIP);
                    self.adjusting.divider = Some((x - area.left()) / area.width());
                    ui.ctx().request_repaint();
                }
                let line = self.divider(rect).unwrap_or(line);
                draw_divider(&ui.painter_at(area), line, r.hovered() || r.dragged());
                let x = line.left();
                (
                    (pos2(x - KNOB, line.bottom()), Align2::RIGHT_BOTTOM),
                    (pos2(x + KNOB, line.bottom()), Align2::LEFT_BOTTOM),
                )
            }
            Compare::Side => {
                let at = self.image_area.center_bottom();
                let shift = vec2(self.pane.unwrap_or_default(), 0.0);
                (
                    (at - shift, Align2::CENTER_BOTTOM),
                    (at, Align2::CENTER_BOTTOM),
                )
            }
        };
        let painter = ui.painter_at(self.view_area);
        for (key, (at, align)) in [("compare-before", left), ("compare-after", right)] {
            let font = egui::FontId::proportional(12.0);
            let text = painter.layout_no_wrap(self.i18n.tr(key), font, Color32::from_gray(230));
            let pad = vec2(6.0, 3.0);
            let up = vec2(0.0, scrollbar::THICKNESS + 6.0);
            let bg = align.anchor_size(at - up, text.size() + pad * 2.0);
            painter.rect_filled(bg, 4.0, Color32::from_black_alpha(170));
            painter.galley(bg.min + pad, text, Color32::WHITE);
        }
    }
}

/// どんな色の上でも見えるよう、白い線を黒でふちどる。
fn draw_divider(painter: &egui::Painter, line: Rect, active: bool) {
    let dark = Color32::from_black_alpha(200);
    let half = LINE / 2.0;
    painter.rect_filled(line.expand2(vec2(half + 1.0, 0.0)), 0.0, dark);
    painter.rect_filled(line.expand2(vec2(half, 0.0)), 0.0, Color32::WHITE);
    let at = line.center();
    let fill = match active {
        true => Color32::WHITE,
        false => Color32::from_gray(210),
    };
    painter.circle(at, KNOB, fill, (1.0, dark));
    for side in [-1.0, 1.0] {
        let tip = at + vec2(side * 6.0, 0.0);
        let base = at.x + side * 2.0;
        let points = vec![tip, pos2(base, at.y - 3.5), pos2(base, at.y + 3.5)];
        painter.add(egui::Shape::convex_polygon(
            points,
            dark,
            egui::Stroke::NONE,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panes_have_the_same_size_on_whole_pixels() {
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            for width in [801.0, 802.0, 1279.5] {
                let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(width, 600.0));
                let (right, shift) = right_pane(area, ppp);
                let left = right.translate(vec2(-shift, 0.0));
                assert!((shift * ppp - (shift * ppp).round()).abs() < 1e-2);
                assert!((right.left() * ppp - (right.left() * ppp).round()).abs() < 1e-2);
                assert!(left.right() < right.left());
                assert!(left.left() >= area.left() - 1.0 / ppp);
            }
        }
    }
}
