//! 画像の情報を、画像の右に出すパネル（シート No.202）。

use std::sync::mpsc::Sender;

use super::*;
use crate::compression::{self, Compression};
use crate::exif_info::{self, Row};
use crate::print;

const WIDTH: f32 = 280.0;
const MARGIN: i8 = 10;

/// ファイルから読んだもの。
struct Answer {
    path: PathBuf,
    exif: Vec<Row>,
    dpi: Option<(f32, f32)>,
    compression: Option<Compression>,
}

/// 使われている色の数。
struct Colors {
    /// 数えた画像（場所と段階）。
    of: (PathBuf, u64),
    rx: Receiver<usize>,
    count: Option<usize>,
}

#[derive(Default)]
pub struct InfoPanel {
    open: bool,
    /// 裏で読む係。開いたときに作る。
    worker: Option<(Sender<PathBuf>, Receiver<Answer>)>,
    /// 読むように頼んだ画像（場所と更新日時）と、読めたもの。
    asked: Option<(PathBuf, Option<std::time::SystemTime>)>,
    answer: Option<Answer>,
    colors: Option<Colors>,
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
                    let answer = Answer {
                        exif: exif_info::read(&path),
                        dpi: print::known_dpi(&path),
                        compression: compression::read(&path),
                        path,
                    };
                    if answers.send(answer).is_err() {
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
        self.count_colors(ui.ctx());
        let mut count = self.settings.count_colors;
        egui::Panel::right("image_info")
            .resizable(false)
            .exact_size(WIDTH)
            .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(MARGIN))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.info_rows(ui, &mut count));
            });
        self.settings.count_colors = count;
    }

    /// 使われている色の数を、裏で数える（オンにしているときだけ）。
    fn count_colors(&mut self, ctx: &egui::Context) {
        let Some(img) = &self.image else { return };
        if !self.settings.count_colors || img.is_animated() {
            self.info.colors = None;
            return;
        }
        let of = (img.path.clone(), img.version);
        if let Some(colors) = self.info.colors.as_mut().filter(|c| c.of == of) {
            if let Ok(count) = colors.rx.try_recv() {
                colors.count = Some(count);
            }
            return;
        }
        let Some(shown) = self.shown_image(ctx) else {
            return;
        };
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            if let Ok(image) = shown.read().and_then(output::pixels) {
                let _ = tx.send(color_count(&image));
                repaint.request_repaint();
            }
        });
        self.info.colors = Some(Colors {
            of,
            rx,
            count: None,
        });
    }

    fn info_rows(&self, ui: &mut egui::Ui, count_colors: &mut bool) {
        let t = |k: &str| self.i18n.tr(k);
        let Some(img) = &self.image else {
            ui.weak(t("info-none"));
            return;
        };
        let (w, h) = img.original_size();
        let pixels = f64::from(w) * f64::from(h) / 1_000_000.0;
        let on_disk = !source::is_unsaved(&img.path);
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
        let answer = self.info.answer.as_ref().filter(|a| a.path == img.path);
        if let Some((w, h)) = self.editing.original_size().filter(|s| *s != (w, h)) {
            row(ui, &t("info-original-size"), &format!("{w} × {h}"));
        }
        row(ui, &t("info-size"), &format!("{w} × {h}  ({pixels:.1} MP)"));
        if img.bits_per_pixel > 0 {
            row(ui, &t("info-depth"), &format!("{} bpp", img.bits_per_pixel));
        }
        // 動かない GIF と PNG は、いつも可逆なので出さない。
        let either = matches!(img.format.as_str(), "WEBP" | "JPEG XL");
        if let Some(compression) = answer
            .and_then(|a| a.compression)
            .filter(|_| img.is_animated() || either)
        {
            let text = match compression {
                Compression::Lossless => t("info-lossless"),
                Compression::Lossy => t("info-lossy"),
                Compression::Mixed { lossless, lossy } => self.i18n.tr_args(
                    "info-mixed",
                    &[
                        ("lossless", &lossless.to_string()),
                        ("lossy", &lossy.to_string()),
                    ],
                ),
            };
            row(ui, &t("info-compression"), &text);
        }
        let turned = |(x, y)| match img.quarter_turns % 2 {
            1 => (y, x),
            _ => (x, y),
        };
        let from_file = || answer.map(|a| a.dpi.map(turned));
        // 読み終えるまでは出さない。
        if let Some(dpi) = self.editing.dpi().or_else(from_file) {
            let text = dpi.map(|(x, y)| match (x - y).abs() < 0.01 {
                true => format!("{} dpi", short(x)),
                false => format!("{} × {} dpi", short(x), short(y)),
            });
            row(
                ui,
                &t("info-dpi"),
                &text.unwrap_or_else(|| t("info-no-dpi")),
            );
            let used = dpi.unwrap_or((print::DEFAULT_DPI, print::DEFAULT_DPI));
            let (w, h) = print::natural_size((w, h), used);
            let (w, h) = (short(w / 10.0), short(h / 10.0));
            row(ui, &t("info-print-size"), &format!("{w} × {h} cm"));
        }
        if let Some(frames) = img.frame_count().filter(|_| img.is_animated()) {
            row(ui, &t("info-frames"), &frames.to_string());
        }
        if on_disk {
            row(ui, &t("info-file-size"), &human_size(img.file_size));
        }
        let memory = u64::from(img.width) * u64::from(img.height) * 4;
        row(ui, &t("info-memory"), &human_size(memory));
        if let Some(text) = img.modified.and_then(local_time) {
            row(ui, &t("info-modified"), &text);
        }
        if let Some(i) = self.list.index.filter(|_| on_disk) {
            let text = format!("{} / {}", self.shown_number(i), self.list.len());
            row(ui, &t("info-order"), &text);
        }
        let time = format!("{} ms", img.load_time.as_millis());
        row(ui, &t("info-load-time"), &time);
        if !img.is_animated() {
            if let Some(count) = self.info.colors.as_ref().and_then(|c| c.count) {
                row(ui, &t("info-colors"), &grouped(count));
            }
            ui.add_space(4.0);
            ui.checkbox(count_colors, t("info-count-colors"));
        }
        ui.add_space(10.0);
        ui.separator();
        ui.strong(t("info-exif"));
        // 読み終えるまでは、何も出さない（すぐ終わるので、文字を出すとちらつく）。
        let Some(Answer { exif, .. }) = answer else {
            return;
        };
        if exif.is_empty() {
            ui.weak(t("info-no-exif"));
        }
        for (key, text) in exif {
            row(ui, &t(key), &text.show(&self.i18n));
        }
    }
}

/// 小数点以下2桁まで。余分な 0 は付けない。
fn short(value: f32) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// 3桁ごとに区切る。
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 使われている色の数（見えない画素は数えない）。
fn color_count(image: &image::RgbaImage) -> usize {
    let mut seen = vec![0u64; (1 << 24) / 64];
    for p in image.pixels().filter(|p| p[3] > 0) {
        let color = u32::from_be_bytes([0, p[0], p[1], p[2]]) as usize;
        seen[color / 64] |= 1 << (color % 64);
    }
    seen.iter().map(|bits| bits.count_ones() as usize).sum()
}

/// 見出しと値。値は選んでコピーできる。
fn row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.add_space(4.0);
    ui.small(label);
    let value = egui::RichText::new(value).color(ui.visuals().widgets.inactive.text_color());
    ui.add(egui::Label::new(value).wrap().selectable(true));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_counted() {
        let mut image =
            image::RgbaImage::from_fn(30, 20, |x, y| image::Rgba([x as u8, y as u8, 255, 255]));
        assert_eq!(color_count(&image), 600);
        image.put_pixel(0, 0, image::Rgba([99, 99, 99, 0]));
        assert_eq!(color_count(&image), 599);
        assert_eq!(grouped(16_777_216), "16,777,216");
        assert_eq!(
            (grouped(100), short(300.0), short(2.5)),
            ("100".into(), "300".into(), "2.5".into())
        );
    }
}
