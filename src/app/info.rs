//! 画像の情報を、画像の右に出すパネル（シート No.202）。

use std::sync::mpsc::Sender;

use super::*;
use crate::exif_info::{self, Row};

const WIDTH: f32 = 280.0;
const MARGIN: i8 = 10;

type Answer = (PathBuf, Vec<Row>);

#[derive(Default)]
pub struct InfoPanel {
    open: bool,
    /// 裏で読む係。開いたときに作る。
    worker: Option<(Sender<PathBuf>, Receiver<Answer>)>,
    /// 読むように頼んだ画像（場所と更新日時）と、読めたもの。
    asked: Option<(PathBuf, Option<std::time::SystemTime>)>,
    answer: Option<Answer>,
}

impl InfoPanel {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self) {
        *self = Self {
            open: !self.open,
            ..Self::default()
        };
    }

    fn ask(&mut self, ctx: &egui::Context, img: &LoadedImage) {
        let key = (img.path.clone(), img.modified);
        if self.asked.as_ref() == Some(&key) {
            return;
        }
        let (tx, _) = self.worker.get_or_insert_with(|| {
            let (tx, jobs) = channel::<PathBuf>();
            let (answers, rx) = channel();
            let ctx = ctx.clone();
            // パネルを閉じると送り口が消えて、スレッドも終わる。
            std::thread::spawn(move || {
                while let Ok(mut path) = jobs.recv() {
                    // 次々に移っているときは、最後のものだけを読む。
                    while let Ok(newer) = jobs.try_recv() {
                        path = newer;
                    }
                    let rows = exif_info::read(&path);
                    if answers.send((path, rows)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
            (tx, rx)
        });
        let _ = tx.send(key.0.clone());
        self.asked = Some(key);
    }
}

impl SabiApp {
    pub(super) fn info_panel(&mut self, ui: &mut egui::Ui) {
        if !self.info.open {
            return;
        }
        if let Some(img) = &self.image {
            self.info.ask(ui.ctx(), img);
        }
        if let Some((_, rx)) = &self.info.worker
            && let Some(answer) = rx.try_iter().last()
        {
            self.info.answer = Some(answer);
        }
        egui::Panel::right("image_info")
            .resizable(false)
            .exact_size(WIDTH)
            .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(MARGIN))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.info_rows(ui));
            });
    }

    fn info_rows(&self, ui: &mut egui::Ui) {
        let t = |k: &str| self.i18n.tr(k);
        let Some(img) = &self.image else {
            ui.weak(t("info-none"));
            return;
        };
        let (w, h) = img.original_size();
        let pixels = f64::from(w) * f64::from(h) / 1_000_000.0;
        let on_disk = !source::is_clipboard(&img.path);
        ui.strong(t("info-image"));
        row(ui, &t("info-name"), &self.shown_name(&img.path, false));
        let (key, dir) = match self.list.is_archive() && img.path.starts_with(&self.list.dir) {
            true => ("info-archive", Some(self.list.dir.as_path())),
            false => ("info-folder", img.path.parent()),
        };
        if let Some(dir) = dir.filter(|_| on_disk) {
            row(ui, &t(key), &dir.display().to_string());
        }
        row(ui, &t("info-format"), &img.format);
        row(ui, &t("info-size"), &format!("{w} × {h}  ({pixels:.1} MP)"));
        if img.bits_per_pixel > 0 {
            row(ui, &t("info-depth"), &format!("{} bpp", img.bits_per_pixel));
        }
        if on_disk {
            row(ui, &t("info-file-size"), &human_size(img.file_size));
        }
        if let Some(text) = img.modified.and_then(local_time) {
            row(ui, &t("info-modified"), &text);
        }
        ui.add_space(10.0);
        ui.separator();
        ui.strong(t("info-exif"));
        // 読み終えるまでは、何も出さない（すぐ終わるので、文字を出すとちらつく）。
        let Some((_, rows)) = self.info.answer.as_ref().filter(|(p, _)| *p == img.path) else {
            return;
        };
        if rows.is_empty() {
            ui.weak(t("info-no-exif"));
        }
        for (key, text) in rows {
            row(ui, &t(key), &text.show(&self.i18n));
        }
    }
}

/// 見出しと値。値は選んでコピーできる。
fn row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.add_space(4.0);
    ui.small(label);
    let value = egui::RichText::new(value).color(ui.visuals().widgets.inactive.text_color());
    ui.add(egui::Label::new(value).wrap().selectable(true));
}
