//! 印刷（シート No.43、No.109〜No.112）。
//!
//! 紙の上のどこに、どの大きさで置くかを決めて（`place`）、プリンターに渡す画素を作る（`Job::render`）。
//! プリンターを選んで渡すところは OS ごとに違う（Windows は GDI、Linux は xdg-desktop-portal と PDF）。

pub mod dialog;
#[cfg(not(windows))]
#[path = "print/linux.rs"]
mod os;
#[cfg(windows)]
#[path = "print/windows.rs"]
mod os;

use std::path::{Path, PathBuf};

use image::{RgbImage, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::exif_info;
use crate::resample::{Method, Params, Region};
use crate::scaler::Source;
use crate::source;
use crate::wallpaper::on_white;

use dialog::labeled;
pub use os::{Copies, Printer, print};

pub const MM_PER_INCH: f32 = 25.4;
/// 解像度の決まっていない画像の DPI 値（MassiGra と同じ）。
pub const DEFAULT_DPI: f32 = 72.0;
/// 引き伸ばして印刷するとき、画素の角が見えないよう、なめらかに増やしておく細かさ。
const SMOOTH_DPI: f32 = 300.0;
/// 一度に作る画素の上限。超えるときは、細かさを落とす。
const MAX_PIXELS: f64 = 120e6;

/// 長さの単位。設定はどれを選んでも mm で持つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Mm,
    Cm,
    Inch,
}

impl Unit {
    pub const ALL: [(Unit, &'static str); 3] = [
        (Unit::Mm, "print-unit-mm"),
        (Unit::Cm, "print-unit-cm"),
        (Unit::Inch, "print-unit-inch"),
    ];

    /// 1単位の長さ（mm）。
    fn mm(self) -> f32 {
        match self {
            Unit::Mm => 1.0,
            Unit::Cm => 10.0,
            Unit::Inch => MM_PER_INCH,
        }
    }
}

/// 印刷する大きさの決め方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeMode {
    /// 余白の内側いっぱい。
    Fit,
    /// 画像の DPI 値に従う。
    Dpi,
    /// 指定した大きさ。
    Fixed,
}

/// 印刷の設定。長さは mm。プリンターの設定は、ここには入れない（次の起動で元に戻る）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintSettings {
    /// 余白：左・上・右・下。
    pub margins: [f32; 4],
    pub size: SizeMode,
    /// 指定した大きさ。回転する前の、画像の幅と高さ。
    pub width: f32,
    pub height: f32,
    pub keep_ratio: bool,
    /// 紙の向きに合わせて、画像を 90 度回転する。
    pub rotate: bool,
    pub unit: Unit,
    /// 用紙の名前（プリンターを後で選ぶ Linux だけ）。
    pub paper: String,
    pub landscape: bool,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            margins: [10.0; 4],
            size: SizeMode::Fit,
            width: 100.0,
            height: 100.0,
            keep_ratio: true,
            rotate: true,
            unit: Unit::Mm,
            paper: "iso_a4".to_owned(),
            landscape: false,
        }
    }
}

/// 紙。長さは mm で、紙の向きに合わせた幅と高さ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paper {
    pub width: f32,
    pub height: f32,
    /// プリンターが印刷できない、端の幅：左・上・右・下。
    pub min_margins: [f32; 4],
}

/// 紙の左上からの場所（mm）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    fn intersect(self, other: Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let width = (self.x + self.width).min(other.x + other.width) - x;
        let height = (self.y + self.height).min(other.y + other.height) - y;
        (width > 0.0 && height > 0.0).then_some(Rect {
            x,
            y,
            width,
            height,
        })
    }
}

/// 画像を置く場所。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// 余白の内側。ここからはみ出した分は印刷しない。
    pub area: Rect,
    /// 画像の全体。
    pub image: Rect,
    /// 右へ 90 度回転して置く。
    pub rotated: bool,
}

/// 画像のもとの大きさ（mm）。
pub fn natural_size((w, h): (u32, u32), (dx, dy): (f32, f32)) -> (f32, f32) {
    (w as f32 / dx * MM_PER_INCH, h as f32 / dy * MM_PER_INCH)
}

/// 画像を置く場所を決める。`position` は、余った所を左右・上下に分ける割合（0〜1。0.5 で中央）。
/// 余白が広すぎて印刷する所が無ければ None。
pub fn place(
    size: (u32, u32),
    dpi: (f32, f32),
    paper: &Paper,
    settings: &PrintSettings,
    position: (f32, f32),
) -> Option<Placed> {
    let margin = |i: usize| settings.margins[i].max(paper.min_margins[i]).max(0.0);
    let area = Rect {
        x: margin(0),
        y: margin(1),
        width: paper.width - margin(0) - margin(2),
        height: paper.height - margin(1) - margin(3),
    };
    if !(area.width >= 1.0 && area.height >= 1.0) || size.0 == 0 || size.1 == 0 {
        return None;
    }
    let natural = natural_size(size, dpi);
    let (w, h) = match settings.size {
        SizeMode::Fixed => (settings.width, settings.height),
        SizeMode::Fit | SizeMode::Dpi => natural,
    };
    // 幅と高さの大小が、紙と画像で逆なら回す。
    let rotated = settings.rotate && (w - h) * (area.width - area.height) < 0.0;
    let (mut w, mut h) = if rotated { (h, w) } else { (w, h) };
    if settings.size == SizeMode::Fit {
        let scale = (area.width / w).min(area.height / h);
        (w, h) = (w * scale, h * scale);
    }
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return None;
    }
    Some(Placed {
        area,
        image: Rect {
            x: area.x + (area.width - w) * position.0,
            y: area.y + (area.height - h) * position.1,
            width: w,
            height: h,
        },
        rotated,
    })
}

/// 印刷の仕事。
pub struct Job {
    /// 印刷の待ちの一覧などに出る名前。
    pub title: String,
    pub image: Source,
    pub dpi: (f32, f32),
    pub settings: PrintSettings,
    pub position: (f32, f32),
    /// OS の画面の親にするウィンドウ（無ければ 0）。Windows では、画面を先に出し終えている。
    #[cfg_attr(windows, allow(dead_code))]
    pub owner: isize,
}

impl Job {
    /// 紙に印刷する画素と、その場所を作る。`max_dpi` より細かくはしない。
    fn render(&self, paper: &Paper, max_dpi: f32) -> Option<(RgbImage, Rect)> {
        let size = self.image.dimensions();
        let placed = place(size, self.dpi, paper, &self.settings, self.position)?;
        let visible = placed.image.intersect(placed.area)?;
        let whole = placed.image;
        // 見える所を、画像の全体を 1×1 としたときの範囲にする。
        let left = (visible.x - whole.x) / whole.width;
        let top = (visible.y - whole.y) / whole.height;
        let right = left + visible.width / whole.width;
        let bottom = top + visible.height / whole.height;
        // 右へ 90 度回すと、もとの (x, y) は (1 - y, x) に来る。もとの向きでの範囲と大きさに戻す。
        let ([x0, y0, x1, y1], (w, h)) = if placed.rotated {
            (
                [top, 1.0 - right, bottom, 1.0 - left],
                (whole.height, whole.width),
            )
        } else {
            ([left, top, right, bottom], (whole.width, whole.height))
        };

        let drawing = self.image.is_drawing();
        let density = |pixels: u32, mm: f32| {
            let dpi = pixels as f32 / (mm / MM_PER_INCH);
            match drawing {
                true => max_dpi,
                false => dpi.clamp(SMOOTH_DPI.min(max_dpi), max_dpi),
            }
        };
        let mut full = [
            f64::from(density(size.0, w) * w / MM_PER_INCH),
            f64::from(density(size.1, h) * h / MM_PER_INCH),
        ];
        let shown = f64::from(x1 - x0) * full[0] * f64::from(y1 - y0) * full[1];
        if shown > MAX_PIXELS {
            let less = (MAX_PIXELS / shown).sqrt();
            full = full.map(|n| n * less);
        }
        let [fw, fh] = full.map(|n| (n.round() as u32).max(1));
        // 端の画素は、少しでも見えていれば入れる。
        let span = |from: f32, to: f32, full: u32| {
            let start = ((from * full as f32 + 0.01).floor().max(0.0) as u32).min(full - 1);
            let end = ((to * full as f32 - 0.01).ceil().max(0.0) as u32).clamp(start + 1, full);
            (start, end)
        };
        let ((sx, ex), (sy, ey)) = (span(x0, x1, fw), span(y0, y1, fh));
        let pixels = self.image.scale(&Params {
            dst_width: fw,
            dst_height: fh,
            region: Region {
                x: sx,
                y: sy,
                width: ex - sx,
                height: ey - sy,
            },
            method: Method::Lanczos3,
            linear_light: false,
        });
        // 画素の端に合わせた、紙の上の場所。
        let part = |n: u32, full: u32| n as f32 / full as f32;
        let (x0, x1) = (part(sx, fw), part(ex, fw));
        let (y0, y1) = (part(sy, fh), part(ey, fh));
        let [left, top, right, bottom] = if placed.rotated {
            [1.0 - y1, x0, 1.0 - y0, x1]
        } else {
            [x0, y0, x1, y1]
        };
        let rect = Rect {
            x: whole.x + left * whole.width,
            y: whole.y + top * whole.height,
            width: (right - left) * whole.width,
            height: (bottom - top) * whole.height,
        };
        let rgb = flatten(&pixels);
        drop(pixels);
        let rgb = match placed.rotated {
            true => image::imageops::rotate90(&rgb),
            false => rgb,
        };
        Some((rgb, rect))
    }
}

/// 白い紙に重ねる。
fn flatten(image: &RgbaImage) -> RgbImage {
    let mut raw = Vec::with_capacity(image.as_raw().len() / 4 * 3);
    for p in image.pixels() {
        raw.extend(on_white(p.0));
    }
    RgbImage::from_raw(image.width(), image.height(), raw).expect("the size is the same")
}

/// 終わり方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    Printed,
    /// 印刷の画面を出せない環境なので、PDF を作った。
    #[cfg_attr(windows, allow(dead_code))]
    Pdf(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// 使う人がやめた。
    Canceled,
    /// 使えるプリンターが無い。
    #[cfg_attr(not(windows), allow(dead_code))]
    NoPrinter,
    /// 余白が広すぎて、印刷する所が無い。
    NoRoom,
    Failed(String),
}

/// ファイルに書かれている解像度（DPI）。無ければ 72。
pub fn dpi_of(path: &Path) -> (f32, f32) {
    known_dpi(path).unwrap_or((DEFAULT_DPI, DEFAULT_DPI))
}

/// ファイルに書かれている解像度（DPI）。
pub fn known_dpi(path: &Path) -> Option<(f32, f32)> {
    let head = source::head(path, 1 << 20).unwrap_or_default();
    let found = header_dpi(&head).or_else(|| exif_info::dpi(path));
    let sane = |(x, y): &(f32, f32)| [x, y].iter().all(|n| (1.0..=100_000.0).contains(*n));
    found.filter(sane)
}

/// BMP・PNG・JPEG（JFIF）の先頭に書かれている解像度。
fn header_dpi(head: &[u8]) -> Option<(f32, f32)> {
    const PER_METER: f32 = 0.0254;
    let long = |at: usize, big: bool| {
        let bytes = head.get(at..at + 4)?.try_into().ok()?;
        Some(match big {
            true => u32::from_be_bytes(bytes),
            false => u32::from_le_bytes(bytes),
        })
    };
    let set = |x: f32, y: f32| (x > 0.0 && y > 0.0).then_some((x, y));
    if head.starts_with(b"BM") {
        // 40 バイト以上のヘッダーにだけある。
        long(14, false).filter(|n| *n >= 40)?;
        let (x, y) = (long(38, false)? as i32, long(42, false)? as i32);
        return set(x as f32 * PER_METER, y as f32 * PER_METER);
    }
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut at = 8;
        loop {
            let len = long(at, true)? as usize;
            match head.get(at + 4..at + 8)? {
                b"pHYs" if head.get(at + 16) == Some(&1) => {
                    let (x, y) = (long(at + 8, true)?, long(at + 12, true)?);
                    return set(x as f32 * PER_METER, y as f32 * PER_METER);
                }
                b"pHYs" | b"IDAT" => return None,
                _ => at = at.checked_add(len)?.checked_add(12)?,
            }
        }
    }
    if head.starts_with(&[0xff, 0xd8]) {
        let short = |at: usize| Some(u16::from_be_bytes(head.get(at..at + 2)?.try_into().ok()?));
        let mut at = 2;
        while head.get(at) == Some(&0xff) {
            let marker = *head.get(at + 1)?;
            if marker == 0xe0 && head.get(at + 4..at + 9) == Some(b"JFIF\0") {
                let (x, y) = (f32::from(short(at + 12)?), f32::from(short(at + 14)?));
                return match head.get(at + 11)? {
                    1 => set(x, y),
                    2 => set(x * 2.54, y * 2.54),
                    _ => None,
                };
            }
            // 画素が始まったら、もう無い。
            if marker == 0xda {
                break;
            }
            at += 2 + usize::from(short(at + 2)?);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const A4: Paper = Paper {
        width: 210.0,
        height: 297.0,
        min_margins: [0.0; 4],
    };

    fn close(a: Rect, b: [f32; 4]) {
        let a = [a.x, a.y, a.width, a.height];
        let near = a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 0.2);
        assert!(near, "{a:?} != {b:?}");
    }

    #[test]
    fn image_fits_inside_the_margins() {
        let mut s = PrintSettings::default();
        let place = |s: &PrintSettings, size| place(size, (72.0, 72.0), &A4, s, (0.5, 0.5));
        let p = place(&s, (100, 100)).unwrap();
        assert!(!p.rotated);
        close(p.image, [10.0, 53.5, 190.0, 190.0]);
        // 横長は、縦長の紙に合わせて回す。
        let p = place(&s, (277, 190)).unwrap();
        assert!(p.rotated);
        close(p.image, [10.0, 10.0, 190.0, 277.0]);
        s.rotate = false;
        assert!(!place(&s, (277, 190)).unwrap().rotated);
        s.margins = [105.0; 4];
        assert_eq!(place(&s, (10, 10)), None);
    }

    #[test]
    fn dpi_and_fixed_sizes() {
        let mut s = PrintSettings {
            size: SizeMode::Dpi,
            rotate: false,
            ..Default::default()
        };
        let p = place((300, 600), (300.0, 300.0), &A4, &s, (0.0, 1.0)).unwrap();
        close(p.image, [10.0, 236.2, 25.4, 50.8]);
        s.size = SizeMode::Fixed;
        (s.width, s.height) = (50.0, 20.0);
        let p = place((1, 1), (72.0, 72.0), &A4, &s, (1.0, 0.0)).unwrap();
        close(p.image, [150.0, 10.0, 50.0, 20.0]);
        // プリンターが印刷できない端は、余白より優先する。
        let paper = Paper {
            min_margins: [15.0, 0.0, 0.0, 0.0],
            ..A4
        };
        let p = place((1, 1), (72.0, 72.0), &paper, &s, (0.0, 0.0)).unwrap();
        close(p.image, [15.0, 10.0, 50.0, 20.0]);
    }

    fn job(size: (u32, u32), settings: PrintSettings, position: (f32, f32)) -> Job {
        // 左上だけ赤、ほかは青。
        let image = RgbaImage::from_fn(size.0, size.1, |x, y| {
            match x < size.0 / 2 && y < size.1 / 2 {
                true => image::Rgba([255, 0, 0, 255]),
                false => image::Rgba([0, 0, 255, 255]),
            }
        });
        Job {
            title: String::new(),
            image: Source::Pixels(Arc::new(image)),
            dpi: (72.0, 72.0),
            settings,
            position,
            owner: 0,
        }
    }

    #[test]
    fn rotated_image_turns_clockwise() {
        let (rgb, rect) = job((400, 200), PrintSettings::default(), (0.5, 0.5))
            .render(&A4, 600.0)
            .unwrap();
        close(rect, [35.75, 10.0, 138.5, 277.0]);
        assert!(rgb.height() > rgb.width());
        // 左上にあった赤は、右上に来る。
        assert_eq!(rgb.get_pixel(rgb.width() - 5, 5).0, [255, 0, 0]);
        assert_eq!(rgb.get_pixel(5, 5).0, [0, 0, 255]);
        assert_eq!(
            rgb.get_pixel(rgb.width() - 5, rgb.height() - 5).0,
            [0, 0, 255]
        );
    }

    #[test]
    fn only_the_part_inside_the_margins_is_made() {
        for rotate in [false, true] {
            let settings = PrintSettings {
                size: SizeMode::Fixed,
                width: 2000.0,
                height: 1000.0,
                rotate,
                ..Default::default()
            };
            let (rgb, rect) = job((400, 200), settings, (0.0, 0.0))
                .render(&A4, 600.0)
                .unwrap();
            close(rect, [10.0, 10.0, 190.0, 277.0]);
            let expected = (
                190.0 / MM_PER_INCH * SMOOTH_DPI,
                277.0 / MM_PER_INCH * SMOOTH_DPI,
            );
            assert!((rgb.width() as f32 - expected.0).abs() < 3.0);
            assert!((rgb.height() as f32 - expected.1).abs() < 3.0);
            // 回すと、左上は、もとの左下の青い所になる。
            let color = if rotate { [0, 0, 255] } else { [255, 0, 0] };
            assert_eq!(rgb.get_pixel(20, 20).0, color);
        }
    }

    #[test]
    fn fine_images_are_kept_or_shrunk() {
        let settings = PrintSettings {
            size: SizeMode::Fixed,
            width: MM_PER_INCH,
            height: MM_PER_INCH,
            ..Default::default()
        };
        let size = |pixels, max| {
            let job = job((pixels, pixels), settings.clone(), (0.5, 0.5));
            job.render(&A4, max).unwrap().0.dimensions()
        };
        assert_eq!(size(400, 600.0), (400, 400));
        assert_eq!(size(900, 600.0), (600, 600));
        assert_eq!(size(10, 600.0), (300, 300));
        assert_eq!(size(10, 200.0), (200, 200));
    }

    #[test]
    fn dpi_is_read_from_the_header() {
        let mut bmp = b"BM".to_vec();
        bmp.resize(54, 0);
        bmp[14] = 40;
        bmp[38..42].copy_from_slice(&11811u32.to_le_bytes());
        bmp[42..46].copy_from_slice(&3780u32.to_le_bytes());
        let (x, y) = header_dpi(&bmp).unwrap();
        assert!((x - 300.0).abs() < 0.1 && (y - 96.0).abs() < 0.1);

        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend([0; 17]);
        png.extend(b"\0\0\0\x09pHYs");
        png.extend(2835u32.to_be_bytes());
        png.extend(2835u32.to_be_bytes());
        png.push(1);
        assert!((header_dpi(&png).unwrap().0 - 72.0).abs() < 0.1);
        *png.last_mut().unwrap() = 0;
        assert_eq!(header_dpi(&png), None);

        let jpeg = |unit| {
            [
                &b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01"[..],
                &[unit, 0, 118, 0, 118],
            ]
            .concat()
        };
        assert_eq!(header_dpi(&jpeg(1)), Some((118.0, 118.0)));
        assert!((header_dpi(&jpeg(2)).unwrap().0 - 299.72).abs() < 0.1);
        assert_eq!(header_dpi(&jpeg(0)), None);
        assert_eq!(header_dpi(b"\xff\xd8"), None);
    }
}
