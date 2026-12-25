//! JPEG XL を読む（jxl-oxide。シート No.203）。色は sRGB に直し、向きは部品が直したものを使う。

use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use image::RgbaImage;
use jxl_oxide::frame::Encoding;
use jxl_oxide::{
    AuxBoxData, EnumColourEncoding, ExtraChannelType, InitializeResult, JxlImage, Moxcms, Render,
    RenderingIntent, UninitializedJxlImage,
};

use crate::decode::normalize_delay;
use crate::manga::PageInfo;
use crate::source;

/// 中身の先頭で、JPEG XL かを見分ける（画素のデータだけのものと、入れ物に入ったもの）。
pub fn is_jxl(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xff, 0x0a]) || bytes.starts_with(b"\x00\x00\x00\x0cJXL \x0d\x0a\x87\x0a")
}

/// 読んだファイル。フレームは頼まれたときに描く。
pub struct Jxl {
    image: JxlImage,
    /// アニメーションの1目盛りの長さ（ミリ秒）。
    tick_ms: f64,
    /// 透明度が、色に掛けてある。
    premultiplied: bool,
    pub truncated: bool,
    pub bits_per_pixel: u16,
}

impl Jxl {
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        let (mut image, mut rest) = start(bytes)?;
        // 途中で切れていたり壊れていたりしても、読めたところまでを使う。
        while !image.is_loading_done() && !rest.is_empty() {
            match image.feed_bytes(rest) {
                Ok(0) | Err(_) => break,
                Ok(n) => rest = &rest[n..],
            }
        }
        let _ = image.finalize();
        let colors = if image.pixel_format().is_grayscale() {
            1
        } else {
            3
        };
        image.set_cms(Moxcms);
        image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
        let meta = &image.image_header().metadata;
        let alpha = meta
            .ec_info
            .iter()
            .find(|e| matches!(e.ty, ExtraChannelType::Alpha { .. }));
        let bits = colors * meta.bit_depth.bits_per_sample()
            + alpha.map_or(0, |a| a.bit_depth.bits_per_sample());
        let premultiplied = alpha.is_some_and(|a| {
            matches!(
                a.ty,
                ExtraChannelType::Alpha {
                    alpha_associated: true
                }
            )
        });
        let tick_ms = meta.animation.as_ref().map_or(0.0, |a| {
            1000.0 * f64::from(a.tps_denominator) / f64::from(a.tps_numerator.max(1))
        });
        Ok(Self {
            tick_ms,
            premultiplied,
            truncated: !image.is_loading_done(),
            bits_per_pixel: bits as u16,
            image,
        })
    }

    /// 全部読めたフレームの数。
    pub fn frame_count(&self) -> usize {
        self.image.num_loaded_keyframes()
    }

    /// 最初のフレーム。途中で切れたファイルでは、読めた部分だけを描く。
    pub fn first(&mut self) -> Result<(RgbaImage, Duration), String> {
        if self.frame_count() > 0 {
            return self.frame(0);
        }
        let render = self
            .image
            .render_loading_frame()
            .map_err(|e| e.to_string())?;
        self.convert(&render)
    }

    pub fn frame(&self, index: usize) -> Result<(RgbaImage, Duration), String> {
        let render = self.image.render_frame(index).map_err(|e| e.to_string())?;
        let delay = self.delay(&render);
        match self.convert_fast(&render, index) {
            Some(image) => Ok((image, delay)),
            None => self.convert(&render),
        }
    }

    fn delay(&self, render: &Render) -> Duration {
        normalize_delay(f64::from(render.duration()) * self.tick_ms)
    }

    /// 写真などのよくある形（1枚の絵の全体が、そのままの向きで小数の値で入っている）を、
    /// 複数のスレッドで RGBA にする。`convert` は1画素ずつ取り出すので、大きい画像では遅い。
    fn convert_fast(&self, render: &Render, index: usize) -> Option<RgbaImage> {
        let (width, height) = (self.image.width(), self.image.height());
        let header = self.image.frame_header(index)?;
        let extra = &self.image.image_header().metadata.ec_info;
        if render.orientation() != 1
            || (header.x0, header.y0, header.width, header.height) != (0, 0, width, height)
            || !extra.is_empty()
        {
            return None;
        }
        let (w, h) = (width as usize, height as usize);
        let planes: Vec<_> = render
            .color_channels()
            .iter()
            .map(|b| b.as_float())
            .collect::<Option<_>>()?;
        if planes.iter().any(|p| (p.width(), p.height()) != (w, h)) {
            return None;
        }
        let [r, g, b] = match planes[..] {
            [v] => [v; 3],
            [r, g, b] => [r, g, b],
            _ => return None,
        };
        let mut out = Vec::new();
        out.try_reserve_exact(w * h * 4).ok()?;
        out.resize(w * h * 4, 255);
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
        let rows = h.div_ceil(threads).max(1);
        std::thread::scope(|s| {
            for (i, part) in out.chunks_mut(rows * w * 4).enumerate() {
                s.spawn(move || {
                    let byte = |v: f32| (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                    for (k, line) in part.chunks_mut(w * 4).enumerate() {
                        let y = i * rows + k;
                        let colors = r.get_row(y).iter().zip(g.get_row(y)).zip(b.get_row(y));
                        for (p, ((r, g), b)) in line.as_chunks_mut::<4>().0.iter_mut().zip(colors) {
                            *p = [byte(*r), byte(*g), byte(*b), 255];
                        }
                    }
                });
            }
        });
        RgbaImage::from_raw(width, height, out)
    }

    fn convert(&self, render: &Render) -> Result<(RgbaImage, Duration), String> {
        let mut stream = render.stream();
        let (width, height) = (stream.width(), stream.height());
        let channels = stream.channels() as usize;
        let row_len = width as usize * channels;
        let mut out = Vec::new();
        out.try_reserve_exact(width as usize * height as usize * 4)
            .map_err(|e| e.to_string())?;
        let mut row = vec![0u8; row_len];
        for _ in 0..height {
            stream.write_to_buffer(&mut row);
            match channels {
                1 => out.extend(row.iter().flat_map(|&v| [v, v, v, 255])),
                2 => out.extend(
                    row.as_chunks::<2>()
                        .0
                        .iter()
                        .flat_map(|&[v, a]| [v, v, v, a]),
                ),
                3 => out.extend(
                    row.as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|&[r, g, b]| [r, g, b, 255]),
                ),
                4 => out.extend_from_slice(&row),
                _ => return Err(format!("unsupported channel count: {channels}")),
            }
        }
        if self.premultiplied && (channels == 2 || channels == 4) {
            for p in out.as_chunks_mut::<4>().0 {
                let a = u32::from(p[3]);
                if a != 0 && a != 255 {
                    for v in &mut p[..3] {
                        *v = ((u32::from(*v) * 255 + a / 2) / a).min(255) as u8;
                    }
                }
            }
        }
        let image = RgbaImage::from_raw(width, height, out).ok_or("bad image size")?;
        Ok((image, self.delay(render)))
    }
}

/// アニメーションを順に読む。
pub struct Frames {
    jxl: Jxl,
    next: usize,
}

impl Frames {
    pub fn new(bytes: &Arc<Vec<u8>>) -> Result<Self, String> {
        Ok(Self {
            jxl: Jxl::open(bytes)?,
            next: 0,
        })
    }

    /// 次のフレーム。終わりは None。
    pub fn next_frame(&mut self) -> Option<Result<(RgbaImage, Duration), String>> {
        if self.next >= self.jxl.frame_count() {
            return None;
        }
        self.next += 1;
        Some(self.jxl.frame(self.next - 1))
    }
}

/// ヘッダーが揃うまで読ませる。残りの、まだ渡していない部分も返す。
fn start(bytes: &[u8]) -> Result<(JxlImage, &[u8]), String> {
    let mut uninit = JxlImage::builder().build_uninit();
    let mut rest = bytes;
    // 初めの部分だけで足りることが多いので、少しずつ増やして渡す。
    let mut step = 4096;
    while !rest.is_empty() {
        let part = &rest[..step.min(rest.len())];
        let used = uninit.feed_bytes(part).map_err(|e| e.to_string())?;
        if used == 0 && part.len() == rest.len() {
            break;
        }
        rest = &rest[used..];
        step *= 2;
        match uninit.try_init().map_err(|e| e.to_string())? {
            InitializeResult::NeedMoreData(u) => uninit = u,
            InitializeResult::Initialized(image) => return Ok((image, rest)),
        }
    }
    Err("incomplete JPEG XL header".into())
}

/// 大きさと、アニメーションか。画素は読まない。
pub fn probe(path: &Path) -> Option<PageInfo> {
    let mut file = source::open(path).ok()?;
    let mut uninit: UninitializedJxlImage = JxlImage::builder().build_uninit();
    let mut buf = Vec::new();
    loop {
        let before = buf.len();
        (&mut file).take(8192).read_to_end(&mut buf).ok()?;
        if buf.len() == before {
            return None;
        }
        let used = uninit.feed_bytes(&buf).ok()?;
        buf.drain(..used);
        match uninit.try_init().ok()? {
            InitializeResult::NeedMoreData(u) => uninit = u,
            InitializeResult::Initialized(image) => {
                return Some(PageInfo {
                    width: image.width(),
                    height: image.height(),
                    animated: image.image_header().metadata.animation.is_some(),
                });
            }
        }
    }
}

/// 可逆で圧縮されているか。画素は読まない。
pub fn is_lossless(bytes: &[u8]) -> Option<bool> {
    let jxl = Jxl::open(bytes).ok()?;
    if jxl.image.image_header().metadata.xyb_encoded {
        return Some(false); // 色を XYB に直すときに、元の値が変わる。
    }
    let mut frames = (0..jxl.image.num_loaded_frames())
        .filter_map(|i| jxl.image.frame(i))
        .map(|f| f.header())
        .peekable();
    frames.peek()?;
    // VarDCT は非可逆。元の値をそのまま残せるのは Modular だけ。
    Some(frames.all(|h| h.encoding == Encoding::Modular && !h.do_ycbcr))
}

/// 入れ物に入っている撮影の情報（TIFF の形のデータ）。
pub fn exif(bytes: &[u8]) -> Option<Vec<u8>> {
    let (mut image, mut rest) = start(bytes).ok()?;
    while !rest.is_empty() {
        match image.feed_bytes(rest) {
            Ok(0) | Err(_) => break,
            Ok(n) => rest = &rest[n..],
        }
    }
    image.finalize().ok()?;
    let AuxBoxData::Data(exif) = image.aux_boxes().first_exif().ok()? else {
        return None;
    };
    let start = exif.tiff_header_offset() as usize;
    exif.payload().get(start..).map(<[u8]>::to_vec)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STILL: &[u8] = include_bytes!("../tests/data/still.jxl");
    const ANIMATED: &[u8] = include_bytes!("../tests/data/animated.jxl");

    #[test]
    fn reads_pixels_and_alpha() {
        // 左が赤、右が半分透明な青の 8×6。可逆で保存してある。
        assert!(is_jxl(STILL));
        let mut jxl = Jxl::open(STILL).unwrap();
        assert!(!jxl.truncated);
        assert_eq!(jxl.bits_per_pixel, 32);
        let (image, _) = jxl.first().unwrap();
        assert_eq!(image.dimensions(), (8, 6));
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(7, 5).0, [0, 0, 255, 128]);
    }

    #[test]
    fn plays_all_frames() {
        // 赤・緑・青の3枚。100ミリ秒ずつ。
        let bytes = Arc::new(ANIMATED.to_vec());
        let mut frames = Frames::new(&bytes).unwrap();
        let mut seen = Vec::new();
        while let Some(f) = frames.next_frame() {
            let (image, delay) = f.unwrap();
            assert_eq!(delay, Duration::from_millis(100));
            seen.push(image.get_pixel(1, 1).0);
        }
        let expected = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
        assert_eq!(seen, expected);
    }

    #[test]
    fn fast_conversion_is_the_same() {
        // 非可逆の 32×24。
        let jxl = Jxl::open(include_bytes!("../tests/data/lossy.jxl")).unwrap();
        let render = jxl.image.render_frame(0).unwrap();
        let fast = jxl.convert_fast(&render, 0).unwrap();
        assert_eq!(fast, jxl.convert(&render).unwrap().0);
    }

    #[test]
    fn tells_lossless_from_lossy() {
        assert_eq!(is_lossless(STILL), Some(true));
        assert_eq!(is_lossless(ANIMATED), Some(true));
        let lossy = include_bytes!("../tests/data/lossy.jxl");
        assert_eq!(is_lossless(lossy), Some(false));
    }

    #[test]
    fn broken_files_do_not_panic() {
        for n in 0..STILL.len() {
            if let Ok(mut jxl) = Jxl::open(&STILL[..n]) {
                assert!(jxl.truncated);
                let _ = jxl.first();
                let _ = is_lossless(&STILL[..n]);
            }
        }
    }
}
