//! 画像ファイルのデコード。静止画と、アニメーション（GIF・WebP・APNG）のフレームを返す。

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};

use crate::anim_stream::{AnimKind, AnimSource};
use crate::manga::PageInfo;
use crate::save::Profile;
use crate::svg::{self, Drawing};
use crate::{color, integrity, jxl, source};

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
    /// SVG なら、描き直すための中身（`first` は原寸で描いたもの）。
    pub drawing: Option<Drawing>,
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
    let bytes = crate::source::read(path).map_err(|e| e.to_string())?;
    decode_bytes(Arc::new(bytes), animate)
}

/// アニメーションは最初のフレームだけをすぐ読み、残りは再生しながら読む（`anim_stream`）。
/// 全フレームを先に展開しないので、長いアニメーションでもすぐ開け、最後まで再生できる。
pub fn decode_bytes(bytes: Arc<Vec<u8>>, animate: bool) -> Result<Decoded, String> {
    if jxl::is_jxl(&bytes) {
        return decode_jxl(bytes, animate);
    }
    let format = image::guess_format(&bytes).ok();
    if format.is_none() && svg::is_svg(&bytes) {
        return decode_svg(&bytes);
    }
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
        let source = AnimSource::new(bytes.clone(), kind);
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
                drawing: None,
            });
        }
        // 1枚も読めないときは、エラーの文言を得るため静止画として読む。
    }

    let image = decode_still(&bytes, false)?;
    Ok(Decoded {
        first: DecodedFrame {
            image,
            delay: Duration::ZERO,
        },
        format: name,
        truncated,
        animation: None,
        bits_per_pixel,
        drawing: None,
    })
}

fn decode_jxl(bytes: Arc<Vec<u8>>, animate: bool) -> Result<Decoded, String> {
    let mut jxl = jxl::Jxl::open(&bytes)?;
    let (image, delay) = jxl.first()?;
    let animated = animate && jxl.frame_count() > 1;
    Ok(Decoded {
        first: DecodedFrame { image, delay },
        format: "JPEG XL".into(),
        truncated: jxl.truncated,
        animation: animated.then_some(AnimSource {
            bytes,
            kind: AnimKind::Jxl,
            frame_count: Some(jxl.frame_count()),
        }),
        bits_per_pixel: jxl.bits_per_pixel,
        drawing: None,
    })
}

fn decode_svg(bytes: &[u8]) -> Result<Decoded, String> {
    let drawing = Drawing::parse(bytes)?;
    Ok(Decoded {
        first: DecodedFrame {
            image: drawing.draw()?,
            delay: Duration::ZERO,
        },
        format: "SVG".into(),
        truncated: false,
        animation: None,
        bits_per_pixel: 0,
        drawing: Some(drawing),
    })
}

/// 画像の大きさ（Exif の向きを直したあと）と、アニメーションかどうか。画素は読まない。
pub fn probe(path: &Path) -> Option<PageInfo> {
    let mut file = source::open(path).ok()?;
    let mut reader = ImageReader::new(&mut file).with_guessed_format().ok()?;
    reader.no_limits();
    let format = reader.format();
    if format.is_none() {
        return probe_other(path);
    }
    let mut decoder = reader.into_decoder().ok()?;
    let (mut width, mut height) = decoder.dimensions();
    use Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
    if let Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) = decoder.orientation() {
        (width, height) = (height, width);
    }
    drop(decoder);
    let animated = match format {
        Some(ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Png) => {
            file.rewind().ok()?;
            match format {
                Some(ImageFormat::Png) => {
                    PngDecoder::new(file).is_ok_and(|d| d.is_apng().unwrap_or(false))
                }
                Some(ImageFormat::WebP) => WebPDecoder::new(file).is_ok_and(|d| d.has_animation()),
                // GIF は、2枚目があるかを見る。
                _ => GifDecoder::new(file)
                    .is_ok_and(|d| d.into_frames().take(2).filter(|f| f.is_ok()).count() > 1),
            }
        }
        _ => false,
    };
    Some(PageInfo {
        width,
        height,
        animated,
    })
}

/// image クレートが知らない形式（JPEG XL・SVG）の `probe`。
fn probe_other(path: &Path) -> Option<PageInfo> {
    if let Some(info) = jxl::probe(path) {
        return Some(info);
    }
    let bytes = source::read(path).ok()?;
    let drawing = svg::is_svg(&bytes).then(|| Drawing::parse(&bytes).ok())??;
    let (width, height) = drawing.dimensions();
    Some(PageInfo {
        width,
        height,
        animated: false,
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

/// JPEG を、縮めた大きさ（1/2・1/4・1/8）で直接展開する。原寸の画素を持たないので、速くて軽い。
pub struct ReducedJpeg<'a> {
    decoder: jpeg_decoder::Decoder<&'a [u8]>,
    orientation: Option<Orientation>,
    profile: Option<moxcms::ColorProfile>,
    /// 向きを直したあとの、原寸の大きさ。
    pub width: u32,
    pub height: u32,
    progressive: bool,
}

impl<'a> ReducedJpeg<'a> {
    /// CMYK など、特別な変換が要るものは None（普通の読み方に任せる）。
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        let mut header = image::codecs::jpeg::JpegDecoder::new(Cursor::new(bytes)).ok()?;
        let orientation = header.orientation().ok();
        let icc = header.icc_profile().ok().flatten();
        let mut decoder = jpeg_decoder::Decoder::new(bytes);
        decoder.read_info().ok()?;
        let info = decoder.info()?;
        use jpeg_decoder::{CodingProcess, PixelFormat};
        if !matches!(info.pixel_format, PixelFormat::RGB24 | PixelFormat::L8) {
            return None;
        }
        let (mut width, mut height) = (u32::from(info.width), u32::from(info.height));
        use Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
        if let Some(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) = orientation {
            (width, height) = (height, width);
        }
        Some(Self {
            decoder,
            orientation,
            profile: icc.and_then(|icc| color::ColorInfo::Icc(icc).profile()),
            width,
            height,
            progressive: info.coding_process == CodingProcess::DctProgressive,
        })
    }

    /// 展開に使うメモリの見積もり（バイト）。プログレッシブは、全部の係数を持つので多い。
    pub fn work_bytes(&self) -> u64 {
        let pixels = u64::from(self.width) * u64::from(self.height);
        pixels / if self.progressive { 1 } else { 8 } * 4
    }

    /// 長い辺が `long` 以上になる、いちばん小さい大きさで読む。原寸でないと足りなければ None。
    pub fn decode(mut self, long: u32) -> Option<RgbaImage> {
        let size = self.width.max(self.height);
        let eighths = [1, 2, 4].into_iter().find(|n| size * n / 8 >= long)?;
        let info = self.decoder.info()?;
        let part = |v: u16| (u32::from(v) * eighths / 8).max(1) as u16;
        let (w, h) = self
            .decoder
            .scale(part(info.width), part(info.height))
            .ok()?;
        let pixels = self.decoder.decode().ok()?;
        let (w, h) = (u32::from(w), u32::from(h));
        let image = match info.pixel_format {
            jpeg_decoder::PixelFormat::L8 => {
                DynamicImage::ImageLuma8(image::GrayImage::from_raw(w, h, pixels)?)
            }
            _ => DynamicImage::ImageRgb8(image::RgbImage::from_raw(w, h, pixels)?),
        };
        let mut rgba = image.into_rgba8();
        if let Some(p) = &self.profile {
            color::rgba_to_srgb(&mut rgba, p);
        }
        let mut image = DynamicImage::ImageRgba8(rgba);
        if let Some(o) = self.orientation {
            image.apply_orientation(o);
        }
        Some(image.into_rgba8())
    }
}

/// PNG を1行ずつ読みながら RGBA にする（元の形式のまま全体を読んでから直すより、メモリが少なくて済む）。
struct PngRows<'a> {
    reader: png::Reader<Cursor<&'a [u8]>>,
    width: u32,
    height: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    /// 16 ビットの行を 8 ビットに直したもの。
    narrow: Vec<u8>,
}

impl<'a> PngRows<'a> {
    /// 飛び飛びに入っているもの（インターレース）、アニメーション、読めないものは None
    /// （普通の読み方に任せる）。
    fn open(bytes: &'a [u8]) -> Option<Self> {
        let mut d = png::Decoder::new(Cursor::new(bytes));
        d.set_limits(png::Limits { bytes: usize::MAX });
        d.set_ignore_text_chunk(true);
        // パレットや 1〜4 ビットは 8 ビットに広げる（image クレートと同じ）。
        d.set_transformations(png::Transformations::EXPAND);
        let reader = d.read_info().ok()?;
        let info = reader.info();
        if info.interlaced || info.animation_control.is_some() {
            return None;
        }
        let (width, height) = info.size();
        let (color, depth) = reader.output_color_type();
        Some(Self {
            reader,
            width,
            height,
            color,
            depth,
            narrow: Vec::new(),
        })
    }

    /// 次の `rows` 行を読んで `out` に足す（終わりに届いたら、そこまで）。壊れていれば None。
    fn read(&mut self, rows: u32, out: &mut Vec<u8>) -> Option<()> {
        use png::{BitDepth, ColorType};
        for _ in 0..rows {
            let Some(row) = self.reader.next_row().ok()? else {
                break;
            };
            let row = match self.depth {
                BitDepth::Sixteen => {
                    self.narrow.clear();
                    let values = row.data().as_chunks::<2>().0.iter();
                    self.narrow.extend(values.map(|b| {
                        let v = u32::from(u16::from_be_bytes(*b));
                        ((v + 128) / 257) as u8
                    }));
                    &self.narrow
                }
                _ => row.data(),
            };
            let row = row.get(..self.width as usize * self.color.samples())?;
            match self.color {
                ColorType::Rgba => out.extend_from_slice(row),
                ColorType::Rgb => {
                    let pixels = row.as_chunks::<3>().0.iter();
                    out.extend(pixels.flat_map(|&[r, g, b]| [r, g, b, 255]));
                }
                ColorType::GrayscaleAlpha => {
                    let pixels = row.as_chunks::<2>().0.iter();
                    out.extend(pixels.flat_map(|&[v, a]| [v, v, v, a]));
                }
                ColorType::Grayscale => out.extend(row.iter().flat_map(|&v| [v, v, v, 255])),
                ColorType::Indexed => return None,
            }
        }
        Some(())
    }
}

fn decode_png_rgba(bytes: &[u8]) -> Option<RgbaImage> {
    let mut rows = PngRows::open(bytes)?;
    let (w, h) = (rows.width, rows.height);
    let mut out = Vec::new();
    out.try_reserve_exact((w as usize).checked_mul(h as usize)?.checked_mul(4)?)
        .ok()?;
    rows.read(h, &mut out)?;
    RgbaImage::from_raw(w, h, out)
}

/// PNG の静止画を、上から帯に分けて読む。全体を展開しないので、とても大きい画像でもメモリが少ない。
/// 結果は `decode` で読んだものと同じ。
pub struct PngBands<'a> {
    rows: PngRows<'a>,
    to_srgb: Option<color::ToSrgb>,
    /// 次に読む行。
    next: u32,
    pub width: u32,
    pub height: u32,
    pub bits_per_pixel: u16,
}

impl<'a> PngBands<'a> {
    /// PNG でないもの、回す必要があるもの、帯で読めないものは None。
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        if image::guess_format(bytes).ok()? != ImageFormat::Png
            || integrity::looks_truncated(bytes, ImageFormat::Png)
        {
            return None;
        }
        let mut decoder = PngDecoder::new(Cursor::new(bytes)).ok()?;
        let orientation = decoder.orientation().ok();
        if orientation.is_some_and(|o| o != Orientation::NoTransforms) {
            return None;
        }
        let icc = decoder.icc_profile().ok().flatten();
        let profile = color::png_color_info(bytes, icc).profile();
        let rows = PngRows::open(bytes)?;
        Some(Self {
            to_srgb: profile.as_ref().and_then(color::ToSrgb::new),
            next: 0,
            width: rows.width,
            height: rows.height,
            bits_per_pixel: original_bpp(bytes, Some(ImageFormat::Png)),
            rows,
        })
    }

    /// 次の `rows` 行（最後は残りだけ）。終わりなら `Some(None)`、壊れていれば None。
    pub fn next(&mut self, rows: u32) -> Option<Option<RgbaImage>> {
        let rows = rows.min(self.height - self.next);
        if rows == 0 {
            return Some(None);
        }
        let mut out = Vec::with_capacity(self.width as usize * rows as usize * 4);
        self.rows.read(rows, &mut out)?;
        if let Some(t) = &mut self.to_srgb {
            t.apply(&mut out);
        }
        self.next += rows;
        RgbaImage::from_raw(self.width, rows, out).map(Some)
    }
}

/// 画像に埋め込まれた、sRGB でない色の情報（保存するとき、そのまま入れられるものだけ）。画素は読まない。
pub fn embedded_profile(bytes: &[u8]) -> Option<Profile> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let format = reader.format();
    let mut decoder = reader.into_decoder().ok()?;
    let icc = decoder.icc_profile().ok().flatten();
    let info = match format {
        Some(ImageFormat::Png) => color::png_color_info(bytes, icc),
        _ => color::ColorInfo::Icc(icc?),
    };
    let color = info.profile()?;
    let color::ColorInfo::Icc(icc) = info else {
        return None;
    };
    (color.color_space == moxcms::DataColorSpace::Rgb).then_some(Profile { icc, color })
}

/// 静止画を、色を sRGB に直さずに、元の画素のまま読む（向きは直す）。
pub fn decode_native(bytes: &[u8]) -> Result<RgbaImage, String> {
    decode_still(bytes, true)
}

/// 静止画を読み、Exifの向きに従って回転する。`native` なら、色を直さない。
fn decode_still(bytes: &[u8], native: bool) -> Result<RgbaImage, String> {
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
            let direct = match format {
                Some(ImageFormat::Jpeg) => decode_jpeg_rgba(bytes),
                Some(ImageFormat::Png) => decode_png_rgba(bytes),
                _ => None,
            };
            let mut rgba = match direct {
                Some(img) => img,
                None => DynamicImage::from_decoder(decoder)
                    .map_err(|e| e.to_string())?
                    .into_rgba8(),
            };
            if let Some(p) = profile.as_ref().filter(|_| !native) {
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
    fn direct_png_matches_the_normal_path() {
        let v = |x: u32, y: u32, k: u32| (x * 1237 + y * 773 + k * 9001) as u16;
        let rgba16 = image::ImageBuffer::from_fn(61, 1100, |x, y| {
            Rgba([v(x, y, 0), v(x, y, 1), v(x, y, 2), v(x, y, 3)])
        });
        let src = DynamicImage::ImageRgba16(rgba16);
        let all = [
            DynamicImage::ImageRgb16(src.to_rgb16()),
            DynamicImage::ImageLuma16(src.to_luma16()),
            DynamicImage::ImageLumaA16(src.to_luma_alpha16()),
            DynamicImage::ImageRgba8(src.to_rgba8()),
            DynamicImage::ImageRgb8(src.to_rgb8()),
            DynamicImage::ImageLuma8(src.to_luma8()),
            DynamicImage::ImageLumaA8(src.to_luma_alpha8()),
            src,
        ];
        for img in all {
            let mut buf = Cursor::new(Vec::new());
            img.write_to(&mut buf, ImageFormat::Png).unwrap();
            let bytes = buf.into_inner();
            let direct = decode_png_rgba(&bytes).unwrap();
            let normal = image::load_from_memory(&bytes).unwrap().into_rgba8();
            assert!(direct == normal, "{:?}", img.color());
            let cut = &bytes[..bytes.len() / 2];
            assert!(decode_png_rgba(cut).is_none(), "途中で切れたもの");
        }
    }

    #[test]
    fn direct_png_reads_palettes_and_low_bit_depths() {
        for depth in [png::BitDepth::One, png::BitDepth::Two, png::BitDepth::Four] {
            for color in [png::ColorType::Grayscale, png::ColorType::Indexed] {
                let mut bytes = Vec::new();
                let mut e = png::Encoder::new(&mut bytes, 13, 5);
                e.set_color(color);
                e.set_depth(depth);
                if color == png::ColorType::Indexed {
                    e.set_palette((0..48).map(|i| i * 5).collect::<Vec<u8>>());
                    e.set_trns(vec![0, 100, 255]);
                }
                let mut w = e.write_header().unwrap();
                let len = (13 * depth as usize).div_ceil(8) * 5;
                let data: Vec<u8> = (0..len).map(|i| (i * 57) as u8).collect();
                w.write_image_data(&data).unwrap();
                w.finish().unwrap();
                let direct = decode_png_rgba(&bytes).unwrap();
                let normal = image::load_from_memory(&bytes).unwrap().into_rgba8();
                assert!(direct == normal, "{color:?} {depth:?}");
            }
        }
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
        let img = decode_still(bytes, false).unwrap();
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
        let out = decode_still(&png, false).unwrap();
        assert!(out.get_pixel(0, 0)[0] > 200, "{:?}", out.get_pixel(0, 0));

        let rgb = image::RgbImage::from_pixel(8, 8, image::Rgb([200, 100, 50]));
        let mut jpg = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 100);
        enc.set_icc_profile(icc).unwrap();
        enc.write_image(rgb.as_raw(), 8, 8, image::ExtendedColorType::Rgb8)
            .unwrap();
        let out = decode_still(&jpg, false).unwrap();
        assert!(out.get_pixel(0, 0)[0] > 205, "{:?}", out.get_pixel(0, 0));
    }
}
