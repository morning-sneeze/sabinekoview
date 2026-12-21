//! 画像ファイルのデコード。静止画と、アニメーション（GIF・WebP・APNG）のフレームを返す。

use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};

use crate::{color, integrity};

/// アニメーションのフレームをメモリに展開する上限（バイト）。超えたらそこで止める。
pub const MAX_ANIMATION_BYTES: usize = 2 << 30;

/// 1枚のフレーム。静止画ならフレームは1枚。
pub struct DecodedFrame {
    pub image: RgbaImage,
    /// 次のフレームまでの時間。
    pub delay: Duration,
}

/// 読み込んだ画像と、その付帯情報。
pub struct Decoded {
    pub frames: Vec<DecodedFrame>,
    pub format: String,
    /// ファイルが途中で切れているように見える（読めた部分だけを表示している）。
    pub truncated: bool,
    /// フレームが多すぎて、途中までしか読んでいない。
    pub frames_limited: bool,
}

impl Decoded {
    pub fn width(&self) -> u32 {
        self.frames[0].image.width()
    }

    pub fn height(&self) -> u32 {
        self.frames[0].image.height()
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
    decode_bytes(&bytes, animate)
}

pub fn decode_bytes(bytes: &[u8], animate: bool) -> Result<Decoded, String> {
    let format = image::guess_format(bytes).ok();
    let name = format
        .map(|f| format!("{f:?}").to_uppercase())
        .unwrap_or_default();
    let truncated = format.is_some_and(|f| integrity::looks_truncated(bytes, f));

    // GIF はアニメーションでなくてもフレームの読み方で読む（途中で切れたファイルでも読めたフレームを出せる）。
    let animated = match format {
        Some(ImageFormat::Gif) => Some(gif_frames(bytes, animate)?),
        Some(ImageFormat::WebP) if animate => webp_frames(bytes)?,
        Some(ImageFormat::Png) if animate => apng_frames(bytes)?,
        _ => None,
    };
    if let Some((frames, stopped_early, limited)) = animated
        && !frames.is_empty()
    {
        return Ok(Decoded {
            frames,
            format: name,
            truncated: truncated || stopped_early,
            frames_limited: limited,
        });
    }

    let image = decode_still(bytes)?;
    Ok(Decoded {
        frames: vec![DecodedFrame {
            image,
            delay: Duration::ZERO,
        }],
        format: name,
        truncated,
        frames_limited: false,
    })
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
            let mut rgba = DynamicImage::from_decoder(decoder)
                .map_err(|e| e.to_string())?
                .into_rgba8();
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

/// (フレーム, 途中のエラーで止まったか, 上限で止めたか)
type FrameResult = (Vec<DecodedFrame>, bool, bool);

fn collect_frames<'a>(frames: image::Frames<'a>, take_all: bool) -> FrameResult {
    let mut out = Vec::new();
    let mut bytes = 0usize;
    for f in frames {
        match f {
            Ok(frame) => {
                let (n, d) = frame.delay().numer_denom_ms();
                let delay = normalize_delay(n as f64 / d.max(1) as f64);
                let image = frame.into_buffer();
                bytes += image.as_raw().len();
                out.push(DecodedFrame { image, delay });
                if !take_all {
                    return (out, false, false);
                }
                if bytes > MAX_ANIMATION_BYTES {
                    return (out, false, true);
                }
            }
            // 読めたフレームがあれば、そこまでを表示する。
            Err(_) if !out.is_empty() => return (out, true, false),
            Err(_) => return (out, false, false),
        }
    }
    (out, false, false)
}

fn gif_frames(bytes: &[u8], animate: bool) -> Result<FrameResult, String> {
    let decoder = GifDecoder::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let result = collect_frames(decoder.into_frames(), animate);
    if result.0.is_empty() {
        // 1枚も読めないときは、エラーの文言を得るため静止画として読み直させる。
        return decode_still(bytes).map(|_| result);
    }
    Ok(result)
}

fn webp_frames(bytes: &[u8]) -> Result<Option<FrameResult>, String> {
    let Ok(decoder) = WebPDecoder::new(Cursor::new(bytes)) else {
        return Ok(None);
    };
    if !decoder.has_animation() {
        return Ok(None);
    }
    Ok(Some(collect_frames(decoder.into_frames(), true)))
}

fn apng_frames(bytes: &[u8]) -> Result<Option<FrameResult>, String> {
    let Ok(decoder) = PngDecoder::new(Cursor::new(bytes)) else {
        return Ok(None);
    };
    if !decoder.is_apng().unwrap_or(false) {
        return Ok(None);
    }
    let apng = decoder.apng().map_err(|e| e.to_string())?;
    Ok(Some(collect_frames(apng.into_frames(), true)))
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
        assert_eq!(d.frames.len(), 1);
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
    fn truncated_jpeg_opens_with_flag() {
        let img = image::RgbImage::from_fn(64, 64, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 4) as u8, 128])
        });
        let mut buf = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, ImageFormat::Jpeg)
            .unwrap();
        let bytes = buf.into_inner();
        let d = decode_bytes(&bytes[..bytes.len() * 2 / 3], true).expect("読めた部分は表示する");
        assert!(d.truncated);
    }

    #[test]
    fn decode_error_is_reported() {
        assert!(decode_bytes(b"not an image", true).is_err());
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
    fn gif_animation_frames_and_delays() {
        let bytes = animated_gif(&[50, 0, 200]);
        let d = decode_bytes(&bytes, true).unwrap();
        assert_eq!(d.frames.len(), 3);
        assert_eq!(d.frames[0].delay, Duration::from_millis(50));
        assert_eq!(
            d.frames[1].delay,
            Duration::from_millis(100),
            "0ms は 100ms とみなす"
        );
        assert_eq!(d.frames[2].delay, Duration::from_millis(200));
        assert!(!d.truncated);

        let first_only = decode_bytes(&bytes, false).unwrap();
        assert_eq!(first_only.frames.len(), 1);
    }

    #[test]
    fn truncated_gif_keeps_decoded_frames() {
        let bytes = animated_gif(&[50, 50, 50, 50]);
        // 最後のフレームの途中で切る。
        let cut = &bytes[..bytes.len() - 20];
        let d = decode_bytes(cut, true).unwrap();
        assert!(
            !d.frames.is_empty() && d.frames.len() < 4,
            "{}",
            d.frames.len()
        );
        assert!(d.truncated);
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
