//! 範囲の選択、クリップボードとのやりとり、新しい画像（シート No.52〜No.57）。

use super::edit::Step;
use super::*;
use crate::edit::Op;
use crate::edit_dialogs::{AreaDialog, NewDialog, Outcome, UnitDialog};
use crate::select::{self, Area, Selection, Unit};
use egui::PointerButton;
use image::RgbaImage;

/// 選択とクリップボードの、画面の側の状態。
#[derive(Default)]
pub struct Selecting {
    pub(super) selection: Selection,
    dialog: Option<Dialog>,
    clip: Option<Clip>,
}

enum Dialog {
    Area(AreaDialog),
    Unit(UnitDialog),
    New(NewDialog),
}

/// 裏で行っている、クリップボードとのやりとり。
struct Clip {
    /// 始めたときに表示していた画像。別の画像に替わっていたら、加工はしない。
    base: Option<(PathBuf, u64)>,
    then: Then,
    rx: Receiver<Result<Clipped, String>>,
}

/// 済んだらすること。
enum Then {
    Nothing,
    /// コピーした範囲を塗る。
    Fill(Area),
    PasteInto(Area),
    Open,
}

enum Clipped {
    Copied,
    Image(Arc<RgbaImage>),
    /// 新しい画像の名前。
    Unsaved(PathBuf),
}

impl Selecting {
    pub fn is_dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// 画像を変える仕事を、裏で行っている。あとの加工は、これが済んでから行う。
    pub fn is_changing(&self) -> bool {
        let clip = self.clip.as_ref();
        clip.is_some_and(|c| matches!(c.then, Then::Fill(_) | Then::PasteInto(_)))
    }

    pub fn close_dialog(&mut self) -> bool {
        match self.dialog.take() {
            Some(Dialog::Area(d)) => {
                self.selection.set(d.before);
                true
            }
            Some(_) => true,
            None => false,
        }
    }
}

impl SabiApp {
    /// 表示中の画像の大きさ（選択範囲の座標）。
    fn pixel_size(&self) -> Option<(u32, u32)> {
        let img = self.image.as_ref()?;
        Some((img.width, img.height)).filter(|s| s.0 > 0 && s.1 > 0)
    }

    /// 表示中の画像を描いている所。
    pub(super) fn image_rect(&self, ctx: &egui::Context) -> Option<Rect> {
        let (mut view, fit) = (self.view, self.fit());
        let rect = view.image_rect(self.image_size()?, self.image_area, &fit);
        Some(snap_rect(rect, ctx.pixels_per_point()))
    }

    /// 選んでいる範囲。
    pub(super) fn selected(&self) -> Option<Area> {
        let size = self.pixel_size()?;
        self.selecting.selection.area().filter(|a| a.fits(size))
    }

    /// クリップボードの画像を、新しい画像として開けるか。
    pub(super) fn can_open_new(&self) -> bool {
        self.editing.can_leave() && self.selecting.clip.is_none()
    }

    pub(super) fn apply_select_action(&mut self, ctx: &egui::Context, action: Action) {
        let area = self.selected();
        match action {
            Action::ToggleSelect if self.selecting.selection.on => self.leave_selection(),
            Action::ToggleSelect | Action::ShowSelect if self.can_edit() => {
                if self.fullscreen {
                    self.show_toast(ctx, self.i18n.tr("select-fullscreen"));
                    return;
                }
                self.selecting.selection.on = true;
                if let (Action::ShowSelect, Some((w, h))) = (action, self.pixel_size()) {
                    self.selecting
                        .selection
                        .set(area.or(Some(Area::full(w, h))));
                    let dialog = AreaDialog { before: area };
                    self.selecting.dialog = Some(Dialog::Area(dialog));
                }
            }
            Action::SetSelectUnit(unit) => {
                if unit == Unit::Custom {
                    let draft = self.settings.select.custom;
                    self.selecting.dialog = Some(Dialog::Unit(UnitDialog { draft }));
                } else {
                    self.settings.select.unit = unit;
                }
            }
            Action::Crop if self.can_edit() => {
                if let Some(area) = area {
                    self.start_step(ctx, Step::Op(Op::Crop(area)));
                }
            }
            Action::Cut if self.can_edit() => {
                if let Some(area) = area {
                    self.copy_shown(ctx, Some(area), Then::Fill(area));
                }
            }
            Action::CopyImage if self.can_edit() => self.copy_shown(ctx, area, Then::Nothing),
            Action::Paste if self.can_edit() => {
                let whole = || {
                    let (w, h) = self.pixel_size()?;
                    (!self.settings.edit.paste_as_new).then(|| Area::full(w, h))
                };
                match area.or_else(whole) {
                    Some(area) => self.read_clipboard(ctx, Then::PasteInto(area)),
                    None => self.read_clipboard(ctx, Then::Open),
                }
            }
            Action::Paste | Action::PasteNew if self.can_open_new() => {
                self.read_clipboard(ctx, Then::Open);
            }
            Action::ShowNew if self.can_open_new() => {
                self.selecting.dialog = Some(Dialog::New(NewDialog {
                    draft: self.settings.new_image.clone(),
                    name: self.i18n.tr("new-untitled"),
                }));
            }
            Action::CloseImage if self.list.current().is_some() || self.image.is_some() => {
                self.remember_shown();
                self.forget_explorer();
                self.stop_slide(ctx);
                self.opening = None;
                self.folder_search = None;
                self.thumbs.close_grid();
                self.set_list(FileList::default());
                self.clear_image();
            }
            _ => {}
        }
    }

    pub(super) fn leave_selection(&mut self) {
        if matches!(self.selecting.dialog, Some(Dialog::Area(_))) {
            self.selecting.dialog = None;
        }
        self.selecting.selection.leave();
    }

    fn start_clip(
        &mut self,
        ctx: &egui::Context,
        then: Then,
        run: impl FnOnce() -> Result<Clipped, String> + Send + 'static,
    ) {
        if self.selecting.clip.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(loader::catch_panic(run));
            repaint.request_repaint();
        });
        let img = self.image.as_ref();
        let base = img.map(|img| (img.path.clone(), img.version));
        self.selecting.clip = Some(Clip { base, then, rx });
    }

    /// 表示中の画像の `area`（None なら全体）を、クリップボードに入れる。
    fn copy_shown(&mut self, ctx: &egui::Context, area: Option<Area>, then: Then) {
        let Some(shown) = self.shown_image(ctx) else {
            return;
        };
        self.start_clip(ctx, then, move || {
            let image = shown.read().and_then(output::pixels)?;
            match area {
                Some(a) => {
                    let part = image::imageops::crop_imm(&*image, a.x, a.y, a.width, a.height);
                    source::copy_image(&part.to_image())?;
                }
                None => source::copy_image(&image)?,
            }
            Ok(Clipped::Copied)
        });
    }

    fn read_clipboard(&mut self, ctx: &egui::Context, then: Then) {
        let opens = matches!(then, Then::Open);
        let name = self.i18n.tr("clipboard-image");
        self.start_clip(ctx, then, move || {
            let image = source::clipboard_image()?;
            Ok(match opens {
                true => Clipped::Unsaved(source::unsaved_path(&name, &image)?),
                false => Clipped::Image(Arc::new(image)),
            })
        });
    }

    /// クリップボードとのやりとりが済んでいれば、続きをする。最小化中も呼ぶこと。
    pub(super) fn follow_clip(&mut self, ctx: &egui::Context) {
        let Some(clip) = &self.selecting.clip else {
            return;
        };
        let result = match clip.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("stopped".to_owned()),
        };
        let Some(clip) = self.selecting.clip.take() else {
            return;
        };
        let reads = !matches!(clip.then, Then::Nothing | Then::Fill(_));
        let fits = clip.base.is_some_and(|base| self.still_shows(&base));
        match (result, clip.then) {
            (Ok(Clipped::Copied), Then::Nothing) => {
                self.show_toast(ctx, self.i18n.tr("clipboard-copied"));
            }
            (Ok(Clipped::Copied), Then::Fill(area)) if fits => {
                let color = self.settings.edit.cut_fill();
                self.step_first(Step::Op(Op::Fill(area, color)));
            }
            (Ok(Clipped::Image(image)), Then::PasteInto(area)) if fits => {
                self.step_first(Step::Op(Op::Paste(area, image)));
            }
            (Ok(Clipped::Unsaved(path)), _) => self.open_path(ctx, &path),
            (Ok(_), _) => {}
            (Err(_), _) if reads => self.show_toast(ctx, self.i18n.tr("clipboard-empty")),
            (Err(reason), _) => {
                let args = [("reason", reason.as_str())];
                self.show_toast(ctx, self.i18n.tr_args("clipboard-error", &args));
            }
        }
        self.run_queue(ctx);
    }

    /// 選択モードでの、左ボタンの操作。
    pub(super) fn select_input(&mut self, ui: &egui::Ui, response: &egui::Response) {
        if !self.selecting.selection.on {
            return;
        }
        if self.fullscreen || self.slide.is_some() {
            self.leave_selection();
            return;
        }
        let ctx = ui.ctx();
        let (Some(rect), Some(size)) = (self.image_rect(ctx), self.pixel_size()) else {
            return;
        };
        let (at, down, dt) = ctx.input(|i| {
            let down = i.pointer.button_down(PointerButton::Primary);
            (i.pointer.latest_pos(), down, i.stable_dt.min(0.1))
        });
        let at = at.map(|at| at + self.pointer_shift);
        let selection = &mut self.selecting.selection;
        if selection.is_dragging()
            && let Some(at) = at
        {
            let slack = self.settings.input.drag_slack;
            selection.moved(at, rect, size, slack, &self.settings.select);
            let scroll = select::auto_scroll(at, self.image_area);
            if scroll != Vec2::ZERO {
                self.view.pan += scroll * dt;
                ctx.request_repaint();
            }
        }
        let selection = &mut self.selecting.selection;
        if !down {
            selection.release();
        }
        if let Some(at) = at.filter(|_| response.hovered() || selection.is_dragging()) {
            ctx.set_cursor_icon(selection.cursor(at, rect, size, self.image_area));
        }
    }

    /// 選択モードで、左ボタンを押した。`keep` なら、動かさずに離しても、今の範囲を残す。
    pub(super) fn select_press(&mut self, ctx: &egui::Context, at: egui::Pos2, keep: bool) {
        if let (Some(rect), Some(size)) = (self.image_rect(ctx), self.pixel_size()) {
            let clip = self.image_area;
            self.selecting.selection.press(at, rect, size, clip, keep);
        }
    }

    pub(super) fn draw_selection(&self, painter: &egui::Painter, rect: Rect) {
        if let (Some(area), Some(size)) = (self.selected(), self.pixel_size()) {
            select::draw(painter, area.on_screen(rect, size));
        }
    }

    /// 選択モードのときの、ステータスバーの続き。
    pub(super) fn select_status(&self, ui: &mut egui::Ui) {
        let tr = |key: &str, args: &[(&str, &str)]| self.i18n.tr_args(key, args);
        let unit = match self.settings.select.label() {
            Some(size) => size,
            None => self.i18n.tr("select-unit-free"),
        };
        ui.label(tr("status-select", &[("unit", &unit)]));
        if let Some(area) = self.selected() {
            let (right, bottom) = area.last();
            let (w, h) = self.pixel_size().unwrap_or((right, bottom));
            let pair = |x: u32, y: u32| (steady::number(x, w), steady::number(y, h));
            let ((x, y), (right, bottom)) = (pair(area.x, area.y), pair(right, bottom));
            ui.separator();
            steady::label(ui, &format!("({x}, {y}) – ({right}, {bottom})"));
            let (width, height) = pair(area.width, area.height);
            ui.separator();
            steady::label(ui, &format!("{width} × {height}"));
        }
        let ctx = ui.ctx();
        let at = ctx.input(|i| i.pointer.latest_pos());
        let before = at.is_some_and(|at| self.is_on_before(at));
        let at = at.map(|at| at + self.pane_shift(at));
        let at = at.filter(|at| self.image_area.contains(*at));
        if let (Some(at), Some(rect), Some(size)) = (at, self.image_rect(ctx), self.pixel_size())
            && let Some((x, y)) = select::pixel_at(at, rect, size)
        {
            ui.separator();
            let (left, top) = (steady::number(x, size.0), steady::number(y, size.1));
            steady::label(ui, &tr("status-cursor", &[("x", &left), ("y", &top)]));
            if let Some([r, g, b, a]) = self.shown_pixel(x, y, before) {
                let [red, green, blue, alpha] = [r, g, b, a].map(|v| steady::number(v, 255));
                let text = match a {
                    255 => format!("{red}, {green}, {blue}"),
                    _ => format!("{red}, {green}, {blue}, {alpha}"),
                };
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                let color = Color32::from_rgba_unmultiplied(r, g, b, a);
                ui.painter().rect_filled(dot, 2.0, color);
                steady::label(ui, &text);
            }
        }
    }

    /// 表示している色。元の画素をまだ読んでいなければ None。
    fn shown_pixel(&self, x: u32, y: u32, before: bool) -> Option<[u8; 4]> {
        if let Some(pixel) = self.adjusting.pixel(x, y, before) {
            return Some(pixel);
        }
        let img = self.image.as_ref()?;
        if img.shown_frame > 0 {
            let frame = self.anim_history.current()?;
            let image = frame.images.first()?;
            let [width, _] = image.resolution();
            let pixel = image.pixels().get(y as usize * width + x as usize)?;
            return Some(pixel.to_srgba_unmultiplied());
        }
        match img.source.as_ref()? {
            Source::Pixels(image) => image.get_pixel_checked(x, y).map(|p| p.0),
            Source::Drawing(_) => None,
        }
    }

    pub(super) fn select_windows(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.selecting.dialog.take() else {
            return;
        };
        let size = self.pixel_size();
        let outcome = match &mut dialog {
            Dialog::Area(d) => {
                let Some(size) = size else { return };
                let whole = Area::full(size.0, size.1);
                let mut area = self.selected().unwrap_or(whole);
                let before = area;
                let outcome = d.show(ctx, &self.i18n, self.image_area, size, &mut area);
                if area != before || self.selected().is_none() {
                    self.selecting.selection.set(Some(area));
                }
                outcome
            }
            Dialog::Unit(d) => d.show(ctx, &self.i18n),
            Dialog::New(d) => d.show(ctx, &self.i18n),
        };
        match (outcome, dialog) {
            (Outcome::Open, dialog) => self.selecting.dialog = Some(dialog),
            (Outcome::Close, dialog) => {
                self.selecting.dialog = Some(dialog);
                self.selecting.close_dialog();
            }
            (Outcome::Go, Dialog::Area(_)) => {}
            (Outcome::Go, Dialog::Unit(d)) => {
                self.settings.select.unit = Unit::Custom;
                self.settings.select.custom = d.draft;
            }
            (Outcome::Go, Dialog::New(d)) => {
                let color = image::Rgba(d.draft.background());
                let (width, height) = (d.draft.width, d.draft.height);
                self.settings.new_image = d.draft;
                let name = match d.name.trim() {
                    "" => self.i18n.tr("new-untitled"),
                    name => name.to_owned(),
                };
                self.start_clip(ctx, Then::Open, move || {
                    let image = RgbaImage::from_pixel(width, height, color);
                    source::unsaved_path(&name, &image).map(Clipped::Unsaved)
                });
            }
        }
    }

    /// 範囲を選べる画像を出していなければ、選択をやめる。別の画像や大きさになったら、範囲だけを消す。
    pub(super) fn follow_selection(&mut self, before: Option<(PathBuf, (u32, u32))>) {
        let now = self
            .image
            .as_ref()
            .map(|i| (i.path.clone(), (i.width, i.height)));
        if before != now {
            self.selecting.selection.set(None);
            // 開いたままの「選択範囲」のダイアログは、新しい画像の全体から始める。
            if let Some(Dialog::Area(d)) = &mut self.selecting.dialog {
                d.before = None;
            }
        }
    }
}
