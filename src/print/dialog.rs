//! 印刷の画面。

use crate::settings_dialog::{SCROLL_BLEED, section, steady};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Color32, Mesh, Pos2, Rect as ScreenRect, Sense, Shape, Stroke, TextureHandle, Vec2};
use egui::{pos2, vec2};

use super::os::Choice;
use super::{Copies, dpi_of, flatten, natural_size, place};
use super::{Job, Paper, Placed, PrintSettings, Printer, Rect, SizeMode, Unit};
use crate::app::{DIALOG_BOTTOM, DIALOG_MARGINS, ShownImage};
use crate::dialog;
use crate::help::Topic;
use crate::i18n::I18n;
use crate::resample::{Method, Params, Region};
use crate::scaler::Source;

const CONTROLS_WIDTH: f32 = 330.0;
const PREVIEW_SIZE: Vec2 = vec2(300.0, 380.0);
/// 見本に使う画像の、長い辺の画素数の上限。
const PREVIEW_PIXELS: f32 = 800.0;
/// 指定できる長さの上限（mm）。
const MAX_LENGTH: f32 = 5000.0;
const LABEL_WIDTH: f32 = 90.0;

/// 読み終わった画像。
struct Loaded {
    source: Source,
    dpi: (f32, f32),
    texture: TextureHandle,
}

/// 印刷するもの。
pub struct Subject {
    pub image: ShownImage,
    /// `dpi` が無いときに、解像度を調べるファイル。
    pub path: PathBuf,
    pub dpi: Option<(f32, f32)>,
    pub title: String,
}

pub struct PrintDialog {
    pub draft: PrintSettings,
    title: String,
    owner: isize,
    reading: Receiver<Result<Loaded, String>>,
    image: Option<Result<Loaded, String>>,
    choice: Choice,
    position: (f32, f32),
    /// 左の項目をすべて見せるのに要る高さ。
    controls_height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Open,
    Close,
    Print,
}

impl PrintDialog {
    /// `printer` は、前に選んだプリンター。
    pub fn new(
        ctx: &egui::Context,
        subject: Subject,
        settings: &PrintSettings,
        printer: Option<Printer>,
        owner: isize,
    ) -> Self {
        let Subject {
            image,
            path,
            dpi,
            title,
        } = subject;
        let (tx, reading) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let loaded = image.read().map(|source| Loaded {
                dpi: dpi.unwrap_or_else(|| dpi_of(&path)),
                texture: preview(&repaint, &source),
                source,
            });
            let _ = tx.send(loaded);
            repaint.request_repaint();
        });
        Self {
            draft: settings.clone(),
            title,
            owner,
            reading,
            image: None,
            choice: Choice::new(ctx, printer),
            position: (0.5, 0.5),
            controls_height: 0.0,
        }
    }

    /// 次に印刷するときのために覚えておくプリンター。
    pub fn printer(&self) -> Option<Printer> {
        self.choice.printer().cloned()
    }

    /// 印刷の仕事にする。
    pub fn into_job(self) -> Option<(Job, Option<Printer>, Copies)> {
        let printer = self.printer();
        let copies = self.choice.copies();
        let image = self.image?.ok()?;
        let job = Job {
            title: self.title,
            image: image.source,
            dpi: image.dpi,
            settings: self.draft,
            position: self.position,
            owner: self.owner,
        };
        Some((job, printer, copies))
    }

    fn poll(&mut self) {
        if self.image.is_none() {
            let result = match self.reading.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("stopped".to_owned()),
            };
            self.image = Some(result);
            // 前に指定した大きさを、この画像の縦横比に合わせる。
            if self.draft.keep_ratio {
                self.follow_ratio(true);
            }
        }
    }

    /// 縦横比を保つように、幅（`from_width`）か高さから、もう一方を決める。
    fn follow_ratio(&mut self, from_width: bool) {
        let Some(Ok(image)) = &self.image else {
            return;
        };
        let (w, h) = natural_size(image.source.dimensions(), image.dpi);
        let d = &mut self.draft;
        if !(w > 0.0 && h > 0.0) {
            return;
        }
        if from_width {
            d.height = (d.width * h / w).clamp(1.0, MAX_LENGTH);
        } else {
            d.width = (d.height * w / h).clamp(1.0, MAX_LENGTH);
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n) -> Outcome {
        self.poll();
        self.choice.poll();

        let mut outcome = Outcome::Open;
        let open = dialog::show(
            ctx,
            i18n,
            i18n.tr("print-title"),
            Some(Topic::Print),
            |ui| {
                let gaps = 8.0 + ui.spacing().item_spacing.x * 2.0;
                ui.set_max_width(CONTROLS_WIDTH + gaps + PREVIEW_SIZE.x);
                let room = ui.ctx().content_rect().height() - 91.0 - DIALOG_MARGINS.y;
                // 左の項目の高さは、OS とフォントで変わる。切れないよう、中身に合わせて広げる。
                let height = PREVIEW_SIZE.y.max(self.controls_height);
                let height = height.min(room).max(120.0);
                let paper = self.choice.paper(&self.draft);
                let placed = self.placed(paper.as_ref());
                ui.horizontal_top(|ui| {
                    ui.allocate_ui(vec2(CONTROLS_WIDTH, height), |ui| {
                        let shown = egui::ScrollArea::vertical()
                            .max_height(height)
                            .auto_shrink(false)
                            .content_margin(egui::Margin::symmetric(0, SCROLL_BLEED))
                            .show(ui, |ui| {
                                ui.vertical(|ui| self.controls(ui, i18n)).response.rect
                            });
                        let needed = shown.inner.height() + f32::from(SCROLL_BLEED) * 2.0;
                        let needed = needed.ceil();
                        if self.controls_height != needed {
                            self.controls_height = needed;
                            ui.ctx().request_discard("print controls");
                        }
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        let size = vec2(PREVIEW_SIZE.x, height - 50.0);
                        self.preview(ui, i18n, size, paper.as_ref(), placed);
                    });
                });
                dialog::footer_line(ui, DIALOG_BOTTOM);
                dialog::footer(ui, |ui| {
                    let label = i18n.tr(Choice::PRINT_BUTTON);
                    if dialog::button(ui, placed.is_some(), &label, "").clicked() {
                        outcome = Outcome::Print;
                    }
                    if dialog::button(ui, true, &i18n.tr("button-cancel"), "").clicked() {
                        outcome = Outcome::Close;
                    }
                });
            },
        );
        if open { outcome } else { Outcome::Close }
    }

    fn placed(&self, paper: Option<&Paper>) -> Option<Placed> {
        let Some(Ok(image)) = &self.image else {
            return None;
        };
        let size = image.source.dimensions();
        place(size, image.dpi, paper?, &self.draft, self.position)
    }

    fn controls(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        self.choice.show(ui, i18n, &mut self.draft, self.owner);
        ui.add_space(8.0);

        section(ui, &t("print-size"), |ui| {
            let d = &mut self.draft;
            ui.radio_value(&mut d.size, SizeMode::Fit, t("print-size-fit"));
            let dpi = match &self.image {
                Some(Ok(image)) => {
                    let dpi = format!("{:.0}", image.dpi.0);
                    i18n.tr_args("print-size-dpi-now", &[("dpi", &dpi)])
                }
                _ => t("print-size-dpi"),
            };
            ui.radio_value(&mut d.size, SizeMode::Dpi, dpi)
                .on_hover_text(t("print-size-dpi-note"));
            ui.radio_value(&mut d.size, SizeMode::Fixed, t("print-size-fixed"));
            let mut changed = None;
            ui.add_enabled_ui(d.size == SizeMode::Fixed, |ui| {
                ui.indent("print-size", |ui| {
                    ui.horizontal(|ui| {
                        ui.label(t("print-width"));
                        if length(ui, &mut d.width, d.unit, 1.0) {
                            changed = Some(true);
                        }
                        ui.label(t("print-height"));
                        if length(ui, &mut d.height, d.unit, 1.0) {
                            changed = Some(false);
                        }
                    });
                    if ui
                        .checkbox(&mut d.keep_ratio, t("print-keep-ratio"))
                        .changed()
                    {
                        changed = Some(true);
                    }
                });
            });
            if let Some(from_width) = changed.filter(|_| self.draft.keep_ratio) {
                self.follow_ratio(from_width);
            }
            let d = &mut self.draft;
            ui.checkbox(&mut d.rotate, t("print-rotate"));
        });
        ui.add_space(8.0);

        section(ui, &t("print-margins"), |ui| {
            let d = &mut self.draft;
            let min = self.choice.paper(d).map_or([0.0; 4], |p| p.min_margins);
            egui::Grid::new("print-margins")
                .num_columns(4)
                .show(ui, |ui| {
                    let names = ["left", "right", "top", "bottom"];
                    for (n, (i, name)) in [0, 2, 1, 3].into_iter().zip(names).enumerate() {
                        ui.label(t(&format!("print-margin-{name}")));
                        // 端の印刷できない幅より小さくは、ならない。
                        let mut shown = d.margins[i].max(min[i]);
                        if length(ui, &mut shown, d.unit, min[i]) {
                            d.margins[i] = shown;
                        }
                        if n == 1 {
                            ui.end_row();
                        }
                    }
                });
        });
        ui.add_space(8.0);
        let d = &mut self.draft;
        labeled(ui, &t("print-unit"), |ui| {
            for (unit, key) in Unit::ALL {
                ui.radio_value(&mut d.unit, unit, t(key));
            }
        });
    }

    fn preview(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        size: Vec2,
        paper: Option<&Paper>,
        placed: Option<Placed>,
    ) {
        let (space, response) = ui.allocate_exact_size(size, Sense::drag());
        let painter = ui.painter_at(space);
        painter.rect_filled(space, 4.0, ui.visuals().extreme_bg_color);
        let message = |text: String| {
            let font = egui::TextStyle::Body.resolve(ui.style());
            let color = ui.visuals().text_color();
            let galley = painter.layout(text, font, color, size.x - 32.0);
            painter.galley(space.center() - galley.size() / 2.0, galley, color);
        };
        if let Some(paper) = paper {
            let scale = ((size.x - 24.0) / paper.width).min((size.y - 24.0) / paper.height);
            let sheet = vec2(paper.width, paper.height) * scale;
            let sheet = ScreenRect::from_center_size(space.center(), sheet);
            painter.rect_filled(sheet, 0.0, Color32::WHITE);
            let on_screen = |r: Rect| {
                let min = sheet.min + vec2(r.x, r.y) * scale;
                ScreenRect::from_min_size(min, vec2(r.width, r.height) * scale)
            };
            if let (Some(placed), Some(Ok(image))) = (placed, &self.image) {
                let area = on_screen(placed.area);
                let mesh = picture(&image.texture, on_screen(placed.image), placed.rotated);
                painter.with_clip_rect(area).add(Shape::mesh(mesh));
                let corners = [
                    area.left_top(),
                    area.right_top(),
                    area.right_bottom(),
                    area.left_bottom(),
                    area.left_top(),
                ];
                let stroke = Stroke::new(1.0, Color32::from_gray(150));
                painter.extend(Shape::dashed_line(&corners, stroke, 4.0, 3.0));
                self.drag(ui, &response, &placed, scale);
            }
        }
        match (&self.image, paper, placed) {
            (Some(Err(e)), ..) => message(i18n.tr_args("print-error", &[("reason", e)])),
            (_, None, _) => message(self.choice.message(i18n)),
            (None, ..) => message(i18n.tr("loading")),
            (_, _, None) => message(i18n.tr("print-no-room")),
            _ => {}
        }

        let Some(placed) = placed else {
            return;
        };
        ui.horizontal(|ui| {
            ui.weak(i18n.tr("print-drag"));
            if ui.small_button(i18n.tr("print-center")).clicked() {
                self.position = (0.5, 0.5);
            }
        });
        let unit = self.draft.unit;
        let shown = |mm: f32| format!("{:.*}", decimals(unit), mm / unit.mm());
        let name = Unit::ALL.into_iter().find(|(u, _)| *u == unit);
        let (w, h) = (shown(placed.image.width), shown(placed.image.height));
        let args = [
            ("width", w.as_str()),
            ("height", h.as_str()),
            ("unit", &i18n.tr(name.map_or("", |(_, key)| key))),
        ];
        let mut text = i18n.tr_args("print-result", &args);
        let (image, area) = (placed.image, placed.area);
        if image.width > area.width + 0.1 || image.height > area.height + 0.1 {
            text = format!("{text}　{}", i18n.tr("print-cut"));
        }
        ui.weak(text);
    }

    /// 見本の画像をつかんで動かす。
    fn drag(&mut self, ui: &egui::Ui, response: &egui::Response, placed: &Placed, scale: f32) {
        let free = vec2(
            placed.area.width - placed.image.width,
            placed.area.height - placed.image.height,
        );
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(match response.dragged() {
                true => egui::CursorIcon::Grabbing,
                false => egui::CursorIcon::Grab,
            });
        }
        if response.dragged() {
            let moved = response.drag_delta() / scale;
            // 余った所が無い向きには動かない。画像のほうが大きければ、見える所が動く。
            let shift = |now: f32, moved: f32, free: f32| match free.abs() > 0.01 {
                true => (now + moved / free).clamp(0.0, 1.0),
                false => now,
            };
            self.position.0 = shift(self.position.0, moved.x, free.x);
            self.position.1 = shift(self.position.1, moved.y, free.y);
            ui.ctx().request_repaint();
        }
    }
}

/// 左に見出しを付けた、1行。
pub fn labeled(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let left = ui.cursor().left();
        ui.label(label);
        ui.add_space((left + LABEL_WIDTH - ui.cursor().left()).max(0.0));
        add(ui);
    });
}

fn decimals(unit: Unit) -> usize {
    match unit {
        Unit::Mm => 1,
        Unit::Cm | Unit::Inch => 2,
    }
}

/// 長さの入力欄。`mm` と `min` は mm で渡す。変えたら true。
fn length(ui: &mut egui::Ui, mm: &mut f32, unit: Unit, min: f32) -> bool {
    let mut value = *mm / unit.mm();
    let decimals = decimals(unit);
    let widest = format!("{:.decimals$}", MAX_LENGTH / unit.mm());
    let drag = egui::DragValue::new(&mut value)
        .range(min / unit.mm()..=MAX_LENGTH / unit.mm())
        .speed(0.2 / unit.mm())
        .max_decimals(decimals);
    let changed = steady(ui, &widest, drag).changed();
    if changed {
        *mm = value * unit.mm();
    }
    changed
}

/// 画像を `to` に描く形。`rotated` なら、右へ 90 度回す。
fn picture(texture: &TextureHandle, to: ScreenRect, rotated: bool) -> Mesh {
    let mut mesh = Mesh::with_texture(texture.id());
    let corners = [
        to.left_top(),
        to.right_top(),
        to.right_bottom(),
        to.left_bottom(),
    ];
    // 画像の中の、左上・右上・右下・左下。右へ回すと、左上には、もとの左下が来る。
    let mut uv: [Pos2; 4] = [
        pos2(0.0, 0.0),
        pos2(1.0, 0.0),
        pos2(1.0, 1.0),
        pos2(0.0, 1.0),
    ];
    if rotated {
        uv.rotate_right(1);
    }
    for (pos, uv) in corners.into_iter().zip(uv) {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv,
            color: Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh
}

/// 見本に使う、小さくした画像。
fn preview(ctx: &egui::Context, source: &Source) -> TextureHandle {
    let (w, h) = source.dimensions();
    let scale = (PREVIEW_PIXELS / w.max(h).max(1) as f32).min(1.0);
    let small = |n: u32| ((n as f32 * scale).round() as u32).max(1);
    let (dst_width, dst_height) = (small(w), small(h));
    let image = flatten(&source.scale(&Params {
        dst_width,
        dst_height,
        region: Region::full(dst_width, dst_height),
        method: Method::Integra,
        linear_light: false,
    }));
    let size = [image.width() as usize, image.height() as usize];
    let color = egui::ColorImage::from_rgb(size, image.as_raw());
    ctx.load_texture("print-preview", color, egui::TextureOptions::LINEAR)
}
