//! 「ジャンプ」のダイアログ：順番を指定してファイルに移る。縮小した見本を出す（シート No.81）。

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{Key, TextureHandle, Vec2, vec2};

use crate::file_list::FileList;
use crate::i18n::I18n;
use crate::thumbs;
use crate::view::RotateOption;

/// 見本を出す枠の大きさ（論理ピクセル）。
const PREVIEW: Vec2 = vec2(280.0, 210.0);
const SIDE_WIDTH: f32 = 260.0;

struct Job {
    path: PathBuf,
    max: [u32; 2],
    rotate: RotateOption,
}

struct Preview {
    path: PathBuf,
    /// 読めなかったら None。
    texture: Option<TextureHandle>,
}

pub struct JumpDialog {
    /// 選んでいる位置（1から）。
    number: usize,
    opened: bool,
    tx: Sender<Job>,
    rx: Receiver<Preview>,
    requested: Option<PathBuf>,
    preview: Option<Preview>,
}

pub enum Outcome {
    Open,
    Close,
    /// この位置（0から）に移って閉じる。
    Go(usize),
}

impl JumpDialog {
    pub fn new(ctx: &egui::Context, index: usize) -> Self {
        let (tx, jobs) = channel::<Job>();
        let (results, rx) = channel();
        let ctx = ctx.clone();
        // ダイアログを閉じると送り口が消えて、スレッドも終わる。
        std::thread::spawn(move || {
            while let Ok(mut job) = jobs.recv() {
                // つまみを動かしている間は、最後に頼まれたものだけを作る。
                while let Ok(newer) = jobs.try_recv() {
                    job = newer;
                }
                let texture = thumbs::make(&job.path, job.max, job.rotate)
                    .map(|image| thumbs::upload(&ctx, "jump-preview", &image));
                let path = job.path;
                if results.send(Preview { path, texture }).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self {
            number: index + 1,
            opened: true,
            tx,
            rx,
            requested: None,
            preview: None,
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        list: &FileList,
        show_preview: &mut bool,
        rotate: RotateOption,
        reversed: bool,
    ) -> Outcome {
        let total = list.len();
        if total == 0 {
            return Outcome::Close; // 開いている間に、すべて無くなった。
        }
        self.number = self.number.clamp(1, total);
        while let Ok(p) = self.rx.try_recv() {
            self.preview = Some(p);
        }
        let path = list.path_at(self.number - 1).unwrap_or(Path::new(""));
        if *show_preview && self.requested.as_deref() != Some(path) {
            self.requested = Some(path.to_path_buf());
            let ppp = ctx.pixels_per_point();
            let _ = self.tx.send(Job {
                path: path.to_path_buf(),
                max: [(PREVIEW.x * ppp) as u32, (PREVIEW.y * ppp) as u32],
                rotate,
            });
        }
        let t = |k: &str| i18n.tr(k);
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        egui::Window::new(t("jump-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .auto_sized()
            .frame(crate::app::dialog_frame(ctx))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(PREVIEW, egui::Sense::hover());
                    ui.painter().rect_filled(rect, 4.0, crate::app::BACKGROUND);
                    if *show_preview && let Some(p) = &self.preview {
                        if let Some(tex) = &p.texture {
                            // 次の見本ができるまでは、前の見本を出しておく（ちらつかせない）。
                            let size = tex.resolution_vec2() / ctx.pixels_per_point();
                            egui::Image::new((tex.id(), size))
                                .paint_at(ui, egui::Rect::from_center_size(rect.center(), size));
                        } else if p.path == path {
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                t("jump-no-preview"),
                                egui::FontId::proportional(13.0),
                                egui::Color32::from_gray(160),
                            );
                        }
                    }
                    ui.vertical(|ui| {
                        ui.set_width(SIDE_WIDTH);
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        ui.add(egui::Label::new(name.as_ref()).truncate())
                            .on_hover_text(name.as_ref());
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(t("jump-number"));
                            let r = ui.add(
                                egui::DragValue::new(&mut self.number)
                                    .range(1..=total)
                                    .speed(0.1),
                            );
                            if std::mem::take(&mut self.opened) {
                                crate::app::focus_number(ctx, &r);
                            }
                            ui.label(format!("/ {total}"));
                        });
                        ui.spacing_mut().slider_width = SIDE_WIDTH - 8.0;
                        let last = total.max(2);
                        let range = if reversed { last..=1 } else { 1..=last };
                        ui.add(egui::Slider::new(&mut self.number, range).show_value(false));
                        ui.checkbox(show_preview, t("jump-preview"));
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let size = vec2(72.0, 0.0);
                            let ok = egui::Button::new(t("button-ok")).min_size(size);
                            go = ui.add(ok).clicked();
                            let no = egui::Button::new(t("button-cancel")).min_size(size);
                            cancel = ui.add(no).clicked();
                        });
                    });
                });
            });
        go |= ctx.input(|i| i.key_pressed(Key::Enter));
        if go {
            Outcome::Go(self.number.clamp(1, total) - 1)
        } else if cancel || !open {
            Outcome::Close
        } else {
            Outcome::Open
        }
    }
}
