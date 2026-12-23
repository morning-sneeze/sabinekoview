//! サムネイルの一覧（グリッド）と、画面の下のフィルムストリップ（シート No.201）。

use super::*;
use crate::thumbs::Thumbs;
use egui::Align;

/// 見本のまわりの余白。
const PAD: f32 = 4.0;
/// グリッドで、見本の下に出すファイル名の高さ。
const NAME_HEIGHT: f32 = 20.0;
const NAME_SIZE: f32 = 12.0;
const CORNER: f32 = 4.0;

#[derive(Default)]
pub struct ThumbView {
    /// 初めて出すときに作る。閉じても、すぐ出し直せるように残す。
    cache: Option<Thumbs>,
    grid: Option<Grid>,
    /// フィルムストリップで、最後に真ん中へ寄せたファイル。
    centered: Option<PathBuf>,
}

struct Grid {
    selected: usize,
    /// 開いたときや一覧が変わったときに、選び直すため。
    shown: Option<PathBuf>,
    /// 選んでいるものが見えるように動かす。
    reveal: Option<Align>,
    columns: usize,
    /// 1画面に入る行の数。
    page: usize,
}

impl ThumbView {
    pub fn is_grid_open(&self) -> bool {
        self.grid.is_some()
    }

    pub fn close_grid(&mut self) {
        self.grid = None;
    }

    pub fn forget(&mut self, path: &Path) {
        if let Some(cache) = &mut self.cache {
            cache.forget(path);
        }
    }

    pub fn clear(&mut self) {
        if let Some(cache) = &mut self.cache {
            cache.clear();
        }
    }
}

/// 見えている範囲と、その前後の、先に作っておく範囲。見えているものを先にする。
fn order(visible: std::ops::Range<usize>, total: usize) -> impl Iterator<Item = usize> {
    let extra = visible.len();
    let after = visible.end..(visible.end + extra).min(total);
    let before = visible.start.saturating_sub(extra)..visible.start;
    visible.chain(after).chain(before.rev())
}

/// `len` 個が `step` ごとに並ぶとき、`from`〜`to` に見えるもの。
fn visible_range(from: f32, to: f32, step: f32, len: usize) -> std::ops::Range<usize> {
    let first = (from / step).floor().max(0.0) as usize;
    let last = (to / step).ceil().max(0.0) as usize;
    first.min(len)..last.min(len)
}

impl SabiApp {
    pub(super) fn toggle_grid(&mut self) {
        if self.thumbs.grid.take().is_none() && self.list.len() > 0 {
            self.thumbs.grid = Some(Grid {
                selected: 0,
                shown: None,
                reveal: None,
                columns: 1,
                page: 1,
            });
        }
    }

    /// 描く用意をする。
    fn prepare_thumbs(&mut self, ctx: &egui::Context) -> &mut Thumbs {
        let side = self.settings.thumbnails.size.points() * ctx.pixels_per_point();
        let cache = self.thumbs.cache.get_or_insert_with(|| Thumbs::new(ctx));
        cache.begin(side.round() as u32, self.settings.rotate);
        cache
    }

    pub(super) fn is_strip_shown(&self) -> bool {
        self.settings.thumbnails.strip
            && !self.fullscreen
            && !self.thumbs.is_grid_open()
            && self.list.len() > 0
    }

    /// 出していないときは、残りを作るのをやめる。
    pub(super) fn rest_unused_thumbs(&mut self) {
        if !self.thumbs.is_grid_open() && !self.settings.thumbnails.strip {
            if let Some(cache) = &mut self.thumbs.cache {
                cache.hide();
            }
            self.thumbs.centered = None;
        }
    }

    /// 1つの見本を描く。
    fn draw_thumb(&mut self, ui: &egui::Ui, rect: Rect, i: usize, marked: bool, hovered: bool) {
        let Some(path) = self.list.path_at(i) else {
            return;
        };
        let visuals = ui.visuals();
        let painter = ui.painter();
        if marked {
            painter.rect_filled(rect, CORNER, visuals.selection.bg_fill);
            let line = egui::Stroke::new(2.0, theme::palette().accent);
            painter.rect_stroke(rect, CORNER, line, egui::StrokeKind::Inside);
        } else if hovered {
            painter.rect_filled(rect, CORNER, visuals.widgets.hovered.weak_bg_fill);
        }
        let texture = self.thumbs.cache.as_mut().and_then(|c| c.get(path));
        match texture {
            Some(Some(texture)) => {
                // 物理ピクセルにそろえて、ぼやけないようにする。
                let ppp = ui.ctx().pixels_per_point();
                let size = texture.resolution_vec2() / ppp;
                let min = rect.center() - size / 2.0;
                let min = pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp);
                egui::Image::new((texture.id(), size)).paint_at(ui, Rect::from_min_size(min, size));
            }
            Some(None) => {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "×",
                    egui::FontId::proportional(20.0),
                    theme::palette().canvas_text,
                );
            }
            None => {}
        }
    }

    /// 画面の下に、横に並べる。漫画モード（右から左）のときは、右から並べる。
    pub(super) fn thumb_strip(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        self.prepare_thumbs(&ctx);
        let total = self.list.len();
        let step = self.settings.thumbnails.size.points() + PAD * 2.0;
        let reversed = self.settings.manga.is_reversed();
        let column = |i: usize| if reversed { total - 1 - i } else { i };
        let current = self.list.current().map(Path::to_path_buf);
        let recenter = current != self.thumbs.centered;
        self.thumbs.centered = current;
        // 縦のホイールでも横に動かす。
        ui.style_mut().always_scroll_the_only_direction = true;
        egui::ScrollArea::horizontal()
            .auto_shrink(false)
            .show_viewport(ui, |ui, viewport| {
                ui.set_width(step * total as f32);
                ui.set_height(step);
                let origin = ui.min_rect().min;
                let cell = |c: usize| {
                    Rect::from_min_size(origin + vec2(step * c as f32, 0.0), Vec2::splat(step))
                };
                if recenter && let Some(i) = self.list.index {
                    let at = cell(column(i));
                    ui.scroll_to_rect_animation(
                        at,
                        Some(Align::Center),
                        egui::style::ScrollAnimation::none(),
                    );
                }
                let columns = visible_range(viewport.left(), viewport.right(), step, total);
                for c in columns.clone() {
                    let i = column(c);
                    let rect = cell(c);
                    let response =
                        ui.interact(rect, ui.scope_id().with(("strip", i)), Sense::click());
                    let marked = self.list.index == Some(i);
                    self.draw_thumb(ui, rect, i, marked, response.hovered());
                    if response.clicked() {
                        actions.push(Action::GoTo(i));
                    }
                    if let Some(path) = self.list.path_at(i) {
                        response.on_hover_text(self.list.label(path));
                    }
                }
                let paths = order(columns, total).filter_map(|c| self.list.path_at(column(c)));
                if let Some(cache) = &self.thumbs.cache {
                    cache.want(paths, self.pending_path.is_some());
                }
            });
    }

    /// 画像の代わりに、画面いっぱいに並べる。
    pub(super) fn thumb_grid(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, theme::palette().canvas);
        self.prepare_thumbs(&ctx);
        let total = self.list.len();
        let current = self.list.current().map(Path::to_path_buf);
        let shown_index = self.list.index;
        let Some(grid) = &mut self.thumbs.grid else {
            return;
        };
        if grid.shown != current {
            grid.shown = current;
            grid.selected = shown_index.unwrap_or(0);
            grid.reveal = Some(Align::Center);
        }
        grid.selected = grid.selected.min(total.saturating_sub(1));
        let width = self.settings.thumbnails.size.points() + PAD * 2.0;
        let height = width + NAME_HEIGHT;
        let bar = ui.spacing().scroll.allocated_width();
        let columns = (((area.width() - bar) / width) as usize).max(1);
        // 余った幅は、左右に分ける。
        let left = ((area.width() - bar - width * columns as f32) / 2.0)
            .max(0.0)
            .floor();
        grid.columns = columns;
        grid.page = ((area.height() / height) as usize).max(1);
        let selected = grid.selected;
        let reveal = grid.reveal.take();
        let rows = total.div_ceil(columns);
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show_viewport(ui, |ui, viewport| {
                ui.set_height(height * rows as f32);
                let origin = ui.min_rect().min + vec2(left, 0.0);
                let cell = |i: usize| {
                    let at = vec2(width * (i % columns) as f32, height * (i / columns) as f32);
                    Rect::from_min_size(origin + at, vec2(width, height))
                };
                if let Some(align) = reveal {
                    // 端にあるときは、見えるところまでだけ動かす。
                    let align = (align == Align::Center).then_some(align);
                    let animation = egui::style::ScrollAnimation::none();
                    ui.scroll_to_rect_animation(cell(selected), align, animation);
                }
                let rows = visible_range(viewport.top(), viewport.bottom(), height, rows);
                let shown = (rows.start * columns).min(total)..(rows.end * columns).min(total);
                for i in shown.clone() {
                    let rect = cell(i);
                    let response =
                        ui.interact(rect, ui.scope_id().with(("grid", i)), Sense::click());
                    let (picture, name_at) = rect.split_top_bottom_at_y(rect.top() + width);
                    self.draw_thumb(ui, picture, i, i == selected, response.hovered());
                    if response.clicked() {
                        actions.push(Action::ToggleGrid);
                        actions.push(Action::GoTo(i));
                    }
                    let Some(path) = self.list.path_at(i) else {
                        continue;
                    };
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let color = match shown_index == Some(i) {
                        true => ui.visuals().strong_text_color(),
                        false => ui.visuals().text_color(),
                    };
                    let font = egui::FontId::proportional(NAME_SIZE);
                    let mut job =
                        egui::text::LayoutJob::simple_singleline(name.to_string(), font, color);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(width - PAD * 2.0);
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    let at =
                        egui::Align2::CENTER_CENTER.align_size_within_rect(galley.size(), name_at);
                    ui.painter().galley(at.min, galley, color);
                    response.on_hover_text(self.list.label(path));
                }
                let paths = order(shown, total).filter_map(|i| self.list.path_at(i));
                if let Some(cache) = &self.thumbs.cache {
                    cache.want(paths, false);
                }
            });
    }

    /// グリッドを出している間のキー。使ったら true。
    pub(super) fn grid_key(&mut self, key: Key, actions: &mut Vec<Action>) -> bool {
        let total = self.list.len();
        let Some(grid) = &mut self.thumbs.grid else {
            return false;
        };
        let last = total.saturating_sub(1);
        let (i, columns) = (grid.selected, grid.columns);
        let page = grid.page * columns;
        let to = match key {
            Key::ArrowLeft => i.saturating_sub(1),
            Key::ArrowRight => (i + 1).min(last),
            Key::ArrowUp if i >= columns => i - columns,
            Key::ArrowDown if i + columns <= last => i + columns,
            // 下の行が途中までのときは、最後のものへ。
            Key::ArrowDown if i / columns < last / columns => last,
            Key::ArrowUp | Key::ArrowDown => i,
            Key::PageUp => i.checked_sub(page).unwrap_or(i % columns),
            Key::PageDown => (i + page).min(last),
            Key::Home => 0,
            Key::End => last,
            Key::Enter | Key::Space => {
                actions.push(Action::ToggleGrid);
                actions.push(Action::GoTo(i));
                return true;
            }
            Key::Escape => {
                actions.push(Action::ToggleGrid);
                return true;
            }
            _ => return false,
        };
        grid.selected = to;
        grid.reveal = Some(Align::Min);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_seen_comes_first() {
        assert_eq!(visible_range(0.0, 100.0, 50.0, 9), 0..2);
        assert_eq!(visible_range(60.0, 160.0, 50.0, 9), 1..4);
        assert_eq!(visible_range(400.0, 900.0, 50.0, 9), 8..9);
        assert_eq!(visible_range(-20.0, 10.0, 50.0, 0), 0..0);
        assert_eq!(order(4..6, 7).collect::<Vec<_>>(), [4, 5, 6, 3, 2]);
        assert_eq!(order(0..0, 0).count(), 0);
    }
}
