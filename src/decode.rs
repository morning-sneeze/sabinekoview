//! 画像ファイルのデコード。静止画と、アニメーション（GIF・WebP・APNG）のフレームを返す。

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};

use crate::anim_stream::{AnimKind, AnimSource};

use crate::{color, integrity};

/// 1枚のフレーム。
pub struct DecodedFrame {
    pub image: RgbaImage,
    /// 次のフレームまでの時間。
    pub delay: Duration,
}

/// 読み込んだ画像と、その付帯情報。
pub struct Decoded {
    /// 静止画、またはアニメーションの最初のフレーム。
    pub first: DecodedFrame,
    pub format: String,
    /// ファイルが途中で切れているように見える（読めた部分だけを表示している）。
    pub truncated: bool,
    /// アニメーションなら、2枚目以降を読むための中身（再生しながら読む）。
    pub animation: Option<AnimSource>,
    /// 元のファイルの1画素あたりのビット数（ステータスバーに出す）。分からなければ 0。
    pub bits_per_pixel: u16,
}

impl Decoded {
    pub fn width(&self) -> u32 {
        self.first.image.width()
    }

    pub fn height(&self) -> u32 {
        self.first.image.height()
    }
}

/// 遅延時間の固定規則：0〜10ms のフレームは 100ms とみなす（GIF・WebP・APNG共通。シートNo.12）。
pub fn normalize_delay(ms: f64) -> Duration {
    let ms = if ms <= 10.0 { 100.0 } else { ms };
    Duration::from_secs_f64(ms / 1000.0)
}

/// ファイルを読む。形式は中身で判定する。`animate` が false ならアニメーションも最初のフレームだけ。
pub fn decode(path: &Path, animate: bool) -> Result<Decoded, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    decode_bytes(Arc::new(bytes), animate)
}

/// アニメーションは最初のフレームだけをすぐ読み、残りは再生しながら読む（`anim_stream`）。
/// 全フレームを先に展開しないので、長いアニメーションでもすぐ開け、最後まで再生できる。
pub fn decode_bytes(bytes: Arc<Vec<u8>>, animate: bool) -> Result<Decoded, String> {
    let format = image::guess_format(&bytes).ok();
    let name = format
        .map(|f| format!("{f:?}").to_uppercase())
        .unwrap_or_default();
    let truncated = format.is_some_and(|f| integrity::looks_truncated(&bytes, f));
    let bits_per_pixel = original_bpp(&bytes, format);

    // GIF はアニメーションでなくてもフレームの読み方で読む（途中で切れたファイルでも読めたフレームを出せる）。
    let kind = match format {
        Some(ImageFormat::Gif) => Some(AnimKind::Gif),
        Some(ImageFormat::WebP) if animate && is_animated_webp(&bytes) => Some(AnimKind::WebP),
        Some(ImageFormat::Png) if animate && is_apng(&bytes) => Some(AnimKind::Apng),
        _ => None,
    };
    if let Some(kind) = kind {
        let source = AnimSource {
            bytes: bytes.clone(),
            kind,
        };
        let first = source
            .frames()
            .ok()
            .and_then(|mut f| f.next())
            .and_then(Result::ok);
        if let Some(frame) = first {
            let (n, d) = frame.delay().numer_denom_ms();
            return Ok(Decoded {
                first: DecodedFrame {
                    delay: normalize_delay(n as f64 / d.max(1) as f64),
                    image: frame.into_buffer(),
                },
                format: name,
                truncated,
                animation: animate.then_some(source),
                bits_per_pixel,
            });
        }
        // 1枚も読めないときは、エラーの文言を得るため静止画として読む。
    }

    let image = decode_still(&bytes)?;
    Ok(Decoded {
        first: DecodedFrame {
            image,
            delay: Duration::ZERO,
        },
        format: name,
        truncated,
        animation: None,
        bits_per_pixel,
    })
}

/// 元のファイルの1画素あたりのビット数。ヘッダーだけを読む。
fn original_bpp(bytes: &[u8], format: Option<ImageFormat>) -> u16 {
    // GIF はパレット（最大256色）なので 8。image クレートは RGBA として報告する。
    if format == Some(ImageFormat::Gif) {
        return 8;
    }
    let Ok(reader) = ImageReader::new(Cursor::new(bytes)).with_guessed_format() else {
        return 0;
    };
    reader
        .into_decoder()
        .map(|d| d.original_color_type().bits_per_pixel())
        .unwrap_or(0)
}

fn is_animated_webp(bytes: &[u8]) -> bool {
    WebPDecoder::new(Cursor::new(bytes)).is_ok_and(|d| d.has_animation())
}

fn is_apng(bytes: &[u8]) -> bool {
    PngDecoder::new(Cursor::new(bytes)).is_ok_and(|d| d.is_apng().unwrap_or(false))
}

/// JPEG を直接 RGBA で読む（RGB で読んでから直すより速い）。読めなければ None（普通の読み方に任せる）。
fn decode_jpeg_rgba(bytes: &[u8]) -> Option<RgbaImage> {
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    // image クレートと同じ条件。
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    d.decode_headers().ok()?;
    if d.input_colorspace()? != ColorSpace::YCbCr {
        return None;
    }
    let (w, h) = d.dimensions()?;
    RgbaImage::from_raw(w as u32, h as u32, d.decode().ok()?)
}

/// 静止画を読み、Exifの向きに従って回転する。
fn decode_still(bytes: &[u8]) -> Result<RgbaImage, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    // 64bit環境では大きな画像も扱う（既定の512MiBの上限を外す）。
    reader.no_limits();
    let format = reader.format();
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().ok();
    let icc = decoder.icc_profile().ok().flatten();
    let info = match format {
        Some(ImageFormat::Png) => color::png_color_info(bytes, icc),
        _ => icc.map_or(color::ColorInfo::Srgb, color::ColorInfo::Icc),
    };
    let profile = info.profile();
    // CMYK・YCCK の JPEG は、CMYK のまま読んでから変換する（色の管理）。
    let cmyk = (format == Some(ImageFormat::Jpeg))
        .then(|| color::decode_jpeg_cmyk(bytes))
        .flatten();
    let mut image = match cmyk {
        Some((w, h, data)) => {
            drop(decoder);
            DynamicImage::ImageRgba8(color::cmyk_to_rgba(w, h, &data, profile.as_ref()))
        }
        None => {
            let direct = (format == Some(ImageFormat::Jpeg))
                .then(|| decode_jpeg_rgba(bytes))
                .flatten();
            let mut rgba = match direct {
                Some(img) => img,
                None => DynamicImage::from_decoder(decoder)
                    .map_err(|e| e.to_string())?
                    .into_rgba8(),
            };
            if let Some(p) = &profile {
                color::rgba_to_srgb(&mut rgba, p);
            }
            DynamicImage::ImageRgba8(rgba)
        }
    };
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    Ok(image.into_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba};

    fn write_and_decode(fmt: ImageFormat, ext: &str) {
        let dir = tempfile::tempdir().unwrap();
        // 拡張子を偽っても中身で判定できることも確かめる。
        let path = dir.path().join(format!("x.{ext}"));
        let src = DynamicImage::ImageRgba8(RgbaImage::from_pixel(5, 3, Rgba([10, 20, 30, 255])));
        let src = if fmt == ImageFormat::Jpeg {
            DynamicImage::ImageRgb8(src.to_rgb8())
        } else {
            src
        };
        src.save_with_format(&path, fmt).unwrap();
        let d = decode(&path, true).unwrap();
        assert_eq!((d.width(), d.height()), (5, 3), "{fmt:?}");
        assert!(!d.format.is_empty());
        assert!(!d.truncated, "{fmt:?}");
        // GIF は1枚でもフレームの読み方で読む（再生のスレッドは1周で止まる）。
        assert!(d.animation.is_none() || fmt == ImageFormat::Gif, "{fmt:?}");
    }

    #[test]
    fn decode_supported_formats() {
        use ImageFormat::*;
        write_and_decode(Png, "png");
        write_and_decode(Bmp, "bmp");
        write_and_decode(Gif, "gif");
        write_and_decode(Jpeg, "jpg");
        write_and_decode(WebP, "webp");
        write_and_decode(Png, "jpg");
    }

    #[test]
    fn direct_jpeg_matches_the_normal_path() {
        let img = image::RgbImage::from_fn(61, 47, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 5) as u8, (x * y) as u8])
        });
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Jpeg).unwrap();
        let bytes = buf.into_inner();
        let direct = decode_jpeg_rgba(&bytes).unwrap();
        let normal = image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert!(direct == normal);
        let photo = include_bytes!("../tests/data/cmyk.jpg");
        assert!(decode_jpeg_rgba(photo).is_none(), "CMYK は別の読み方をする");
    }

    #[test]
    fn truncated_jpeg_opens_with_flag() {
        let img = image::RgbImage::from_fn(64, 64, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 4) as u8, 128])
        });
        let mut buf = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, ImageFormat::Jpeg)
            .unwrap();
        let bytes = buf.into_inner();
        let d = decode_bytes(Arc::new(bytes[..bytes.len() * 2 / 3].to_vec()), true)
            .expect("読めた部分は表示する");
        assert!(d.truncated);
    }

    #[test]
    fn decode_error_is_reported() {
        assert!(decode_bytes(Arc::new(b"not an image".to_vec()), true).is_err());
        let dir = tempfile::tempdir().unwrap();
        assert!(decode(&dir.path().join("missing.png"), true).is_err());
    }

    fn animated_gif(delays_ms: &[u32]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut out);
            enc.set_repeat(Repeat::Infinite).unwrap();
            for (i, &ms) in delays_ms.iter().enumerate() {
                let v = (i * 60) as u8;
                let img = RgbaImage::from_pixel(8, 6, Rgba([v, 255 - v, 0, 255]));
                enc.encode_frame(Frame::from_parts(
                    img,
                    0,
                    0,
                    Delay::from_numer_denom_ms(ms, 1),
                ))
                .unwrap();
            }
        }
        out
    }

    #[test]
    fn gif_animation_first_frame_and_stream() {
        let bytes = animated_gif(&[50, 0, 200]);
        let d = decode_bytes(Arc::new(bytes.clone()), true).unwrap();
        assert_eq!(d.first.delay, Duration::from_millis(50));
        assert!(!d.truncated);
        // 2枚目以降は再生しながら読む。遅延の規則もそこで当てる。
        let delays: Vec<Duration> = d
            .animation
            .expect("アニメーション")
            .frames()
            .unwrap()
            .map(|f| {
                let (n, d) = f.unwrap().delay().numer_denom_ms();
                normalize_delay(n as f64 / d as f64)
            })
            .collect();
        assert_eq!(
            delays,
            [50, 100, 200].map(Duration::from_millis),
            "0ms は 100ms とみなす"
        );

        let first_only = decode_bytes(Arc::new(bytes), false).unwrap();
        assert!(first_only.animation.is_none());
    }

    #[test]
    fn truncated_gif_still_opens() {
        let bytes = animated_gif(&[50, 50, 50, 50]);
        // 最後のフレームの途中で切る。
        let cut = bytes[..bytes.len() - 20].to_vec();
        let d = decode_bytes(Arc::new(cut), true).unwrap();
        assert!(d.truncated);
        let n = d
            .animation
            .unwrap()
            .frames()
            .unwrap()
            .take_while(Result::is_ok)
            .count();
        assert!((1..4).contains(&n), "{n}");
    }

    #[test]
    fn delay_rule() {
        assert_eq!(normalize_delay(0.0), Duration::from_millis(100));
        assert_eq!(normalize_delay(10.0), Duration::from_millis(100));
        assert_eq!(normalize_delay(20.0), Duration::from_millis(20));
    }
}

#[cfg(test)]
mod color_tests {
    use super::*;

    #[test]
    fn cmyk_jpeg_colors() {
        // PIL で作った CMYK の JPEG（Adobe の APP14 付き）。左から白・シアン・黒・オレンジ。
        let bytes = include_bytes!("../tests/data/cmyk.jpg");
        let img = decode_still(bytes).unwrap();
        let expect = [[255, 255, 255], [0, 255, 255], [0, 0, 0], [255, 127, 0]];
        for (i, e) in expect.iter().enumerate() {
            let p = img.get_pixel(i as u32 * 4 + 2, 1);
            for c in 0..3 {
                assert!((p[c] as i32 - e[c]).abs() <= 6, "{i}: {p:?} vs {e:?}");
            }
        }
    }

    #[test]
    fn embedded_icc_is_applied() {
        use image::ImageEncoder;
        let icc = moxcms::ColorProfile::new_display_p3().encode().unwrap();
        let img = RgbaImage::from_pixel(8, 8, image::Rgba([200, 100, 50, 255]));
        let mut png = Vec::new();
        let mut enc = image::codecs::png::PngEncoder::new(&mut png);
        enc.set_icc_profile(icc.clone()).unwrap();
        enc.write_image(img.as_raw(), 8, 8, image::ExtendedColorType::Rgba8)
            .unwrap();
        let out = decode_still(&png).unwrap();
        assert!(out.get_pixel(0, 0)[0] > 200, "{:?}", out.get_pixel(0, 0));

        let rgb = image::RgbImage::from_pixel(8, 8, image::Rgb([200, 100, 50]));
        let mut jpg = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 100);
        enc.set_icc_profile(icc).unwrap();
        enc.write_image(rgb.as_raw(), 8, 8, image::ExtendedColorType::Rgb8)
            .unwrap();
        let out = decode_still(&jpg).unwrap();
        assert!(out.get_pixel(0, 0)[0] > 205, "{:?}", out.get_pixel(0, 0));
    }
}
