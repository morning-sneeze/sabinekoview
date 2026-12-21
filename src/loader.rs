//! 画像の読み込み（別スレッド）と、表示用の縮小画像の段の作成。

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use egui::{ColorImage, TextureHandle, TextureOptions};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};

use crate::integrity;

/// 読み込んだ画像。テクスチャは表示用の段（原寸、1/2、1/4 …）を持つ。
pub struct LoadedImage {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    /// 元のファイルの形式名。
    pub format: String,
    /// ファイルが途中で切れていて、読めた部分だけを表示している。
    pub truncated: bool,
    /// textures[0] が段 `base_level` にあたる。原寸がGPUの上限を超える場合は base_level > 0。
    pub textures: Vec<TextureHandle>,
    pub base_level: usize,
    pub file_size: u64,
    pub load_time: Duration,
}

pub struct Request {
    pub id: u64,
    pub path: PathBuf,
    pub max_texture_side: usize,
    pub texture_options: TextureOptions,
}

pub struct Response {
    pub id: u64,
    pub path: PathBuf,
    pub result: Result<LoadedImage, String>,
}

/// 読み込み用のスレッド。新しい依頼が来たら古い依頼は飛ばす。
pub struct Loader {
    tx: Sender<Request>,
    pub rx: Receiver<Response>,
}

impl Loader {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, req_rx) = channel::<Request>();
        let (res_tx, rx) = channel::<Response>();
        std::thread::Builder::new()
            .name("image-loader".into())
            .spawn(move || {
                while let Ok(mut req) = req_rx.recv() {
                    // たまった依頼は最後のものだけ処理する（キーを押し続けたとき用）。
                    while let Ok(newer) = req_rx.try_recv() {
                        req = newer;
                    }
                    let result = load(&ctx, &req);
                    let resp = Response {
                        id: req.id,
                        path: req.path,
                        result,
                    };
                    if res_tx.send(resp).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("failed to spawn loader thread");
        Self { tx, rx }
    }

    pub fn request(&self, req: Request) {
        let _ = self.tx.send(req);
    }
}

fn load(ctx: &egui::Context, req: &Request) -> Result<LoadedImage, String> {
    let start = Instant::now();
    let file_size = std::fs::metadata(&req.path).map(|m| m.len()).unwrap_or(0);
    let Decoded {
        image: img,
        format,
        truncated,
    } = decode(&req.path)?;
    let (width, height) = (img.width(), img.height());
    let levels = build_levels(img.into_rgba8());
    let base_level = levels
        .iter()
        .position(|l| {
            l.width() as usize <= req.max_texture_side
                && l.height() as usize <= req.max_texture_side
        })
        .unwrap_or(levels.len() - 1);
    let name = req.path.to_string_lossy();
    let textures = levels
        .into_iter()
        .enumerate()
        .skip(base_level)
        .map(|(i, l)| {
            let size = [l.width() as usize, l.height() as usize];
            let color = ColorImage::from_rgba_unmultiplied(size, l.as_raw());
            ctx.load_texture(format!("{name}#{i}"), color, req.texture_options)
        })
        .collect();
    Ok(LoadedImage {
        path: req.path.clone(),
        width,
        height,
        format,
        truncated,
        textures,
        base_level,
        file_size,
        load_time: start.elapsed(),
    })
}

/// 読み込んだ画像と、その付帯情報。
pub struct Decoded {
    pub image: DynamicImage,
    pub format: String,
    /// ファイルが途中で切れているように見える（読めた部分だけを表示している）。
    pub truncated: bool,
}

/// ファイルを読み、Exifの向きに従って回転した画像を返す。形式は中身で判定する。
pub fn decode(path: &Path) -> Result<Decoded, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut reader = ImageReader::new(Cursor::new(&bytes[..]))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    // 64bit環境では大きな画像も扱う（既定の512MiBの上限を外す）。
    reader.no_limits();
    let image_format = reader.format();
    let format = image_format
        .map(|f| format!("{f:?}").to_uppercase())
        .unwrap_or_default();
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    let truncated = image_format.is_some_and(|f| integrity::looks_truncated(&bytes, f));
    Ok(Decoded {
        image,
        format,
        truncated,
    })
}

/// 段の最小の大きさ。これより小さい段は作らない。
const MIN_LEVEL_SIDE: u32 = 64;

/// 原寸から 1/2 ずつ縮めた段を作る（GPUのミップマップの代わり。大きく縮小しても荒れにくくする）。
/// 本格的な拡大縮小エンジン（Lanczos3 など）は別に入れる。
pub fn build_levels(base: RgbaImage) -> Vec<RgbaImage> {
    let mut levels = vec![base];
    loop {
        let last = levels.last().expect("non-empty");
        if last.width().max(last.height()) <= MIN_LEVEL_SIDE
            || last.width() == 1
            || last.height() == 1
        {
            break;
        }
        let next = halve(last);
        levels.push(next);
    }
    levels
}

/// 2×2の平均で半分にする。アルファで重みを付けて、透明部分の色がにじまないようにする。
pub fn halve(src: &RgbaImage) -> RgbaImage {
    let (w, h) = src.dimensions();
    let nw = w.div_ceil(2);
    let nh = h.div_ceil(2);
    let mut out = RgbaImage::new(nw, nh);
    for y in 0..nh {
        let y0 = (2 * y).min(h - 1);
        let y1 = (2 * y + 1).min(h - 1);
        for x in 0..nw {
            let x0 = (2 * x).min(w - 1);
            let x1 = (2 * x + 1).min(w - 1);
            let px = [
                src.get_pixel(x0, y0).0,
                src.get_pixel(x1, y0).0,
                src.get_pixel(x0, y1).0,
                src.get_pixel(x1, y1).0,
            ];
            let a_sum: u32 = px.iter().map(|p| p[3] as u32).sum();
            let mut rgba = [0u8; 4];
            for (c, out_c) in rgba.iter_mut().take(3).enumerate() {
                let s: u32 = px.iter().map(|p| p[c] as u32 * p[3] as u32).sum();
                // 全部が透明なら色は 0 のまま。
                *out_c = (s + a_sum / 2).checked_div(a_sum).unwrap_or(0) as u8;
            }
            rgba[3] = ((a_sum + 2) / 4) as u8;
            out.put_pixel(x, y, image::Rgba(rgba));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn halve_sizes_and_values() {
        let mut img = RgbaImage::new(3, 2);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = Rgba([(x * 100) as u8, (y * 100) as u8, 0, 255]);
        }
        let h = halve(&img);
        assert_eq!(h.dimensions(), (2, 1));
        assert_eq!(h.get_pixel(0, 0).0, [50, 50, 0, 255]);
        // 奇数幅の端は同じ列を2回使う。
        assert_eq!(h.get_pixel(1, 0).0, [200, 50, 0, 255]);
    }

    #[test]
    fn halve_ignores_color_of_transparent_pixels() {
        let mut img = RgbaImage::new(2, 2);
        img.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        img.put_pixel(1, 0, Rgba([0, 255, 0, 0]));
        img.put_pixel(0, 1, Rgba([0, 255, 0, 0]));
        img.put_pixel(1, 1, Rgba([0, 255, 0, 0]));
        let p = halve(&img).get_pixel(0, 0).0;
        assert_eq!(&p[..3], &[255, 0, 0]);
        assert_eq!(p[3], 64);
    }

    #[test]
    fn levels_stop_at_min_side() {
        let levels = build_levels(RgbaImage::new(1000, 300));
        let sizes: Vec<_> = levels.iter().map(|l| l.dimensions()).collect();
        assert_eq!(
            sizes,
            [(1000, 300), (500, 150), (250, 75), (125, 38), (63, 19)]
        );
        assert_eq!(build_levels(RgbaImage::new(10, 10)).len(), 1);
    }

    fn write_and_decode(fmt: image::ImageFormat, ext: &str) {
        let dir = tempfile::tempdir().unwrap();
        // 拡張子を偽っても中身で判定できることも確かめる。
        let path = dir.path().join(format!("x.{ext}"));
        let src = DynamicImage::ImageRgba8(RgbaImage::from_pixel(5, 3, Rgba([10, 20, 30, 255])));
        let src = if fmt == image::ImageFormat::Jpeg {
            DynamicImage::ImageRgb8(src.to_rgb8())
        } else {
            src
        };
        src.save_with_format(&path, fmt).unwrap();
        let d = decode(&path).unwrap();
        assert_eq!((d.image.width(), d.image.height()), (5, 3), "{fmt:?}");
        assert!(!d.format.is_empty());
        assert!(!d.truncated, "{fmt:?}");
    }

    #[test]
    fn decode_supported_formats() {
        use image::ImageFormat::*;
        write_and_decode(Png, "png");
        write_and_decode(Bmp, "bmp");
        write_and_decode(Gif, "gif");
        write_and_decode(Jpeg, "jpg");
        write_and_decode(WebP, "webp");
        write_and_decode(Png, "jpg");
    }

    #[test]
    fn truncated_jpeg_opens_with_flag() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cut.jpg");
        let img = image::RgbImage::from_fn(64, 64, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 4) as u8, 128])
        });
        DynamicImage::ImageRgb8(img).save(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() * 2 / 3]).unwrap();
        let d = decode(&path).expect("読めた部分は表示する");
        assert!(d.truncated);
    }

    #[test]
    fn decode_error_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.png");
        std::fs::write(&path, b"not an image").unwrap();
        assert!(decode(&path).is_err());
        assert!(decode(&dir.path().join("missing.png")).is_err());
    }
}
