//! アニメーション WebP を複数のスレッドで読む。
//!
//! アニメーション WebP の各フレームの中身（VP8 / VP8L と透明度の ALPH）は、ほかのフレームに
//! 頼らずにデコードできる。前のフレームに頼るのは、キャンバスへの重ね合わせと消去だけで、
//! これは軽い。そこで、フレームの中身のデコードを複数のスレッドに分けて先に進め、
//! 重ね合わせだけを順番に行う。1080p・60fps のように、1枚ずつでは読むのが間に合わない
//! アニメーションでも、コアの数に応じて速く読める。
//!
//! 入れ物（RIFF）の読み取りは自前で行い、フレームの中身のデコードは image-webp に任せる
//! （1枚の静止画として包み直して渡す）。

use std::io::Cursor;
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

use image::RgbaImage;

use crate::decode::normalize_delay;

/// 1枚のフレームの置き場所と中身の場所。
#[derive(Debug, Clone)]
pub struct FrameInfo {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub delay: Duration,
    /// 前のキャンバスにアルファで重ねる（偽ならそのまま上書き）。
    pub blend: bool,
    /// 次のフレームの前に、このフレームの範囲を透明に戻す。
    pub dispose: bool,
    /// ALPH チャンク（あれば）の中身。
    alpha: Option<Range<usize>>,
    /// VP8 / VP8L チャンクの中身と、どちらか。
    image: Range<usize>,
    lossless: bool,
}

/// アニメーション WebP の全体。
#[derive(Debug, Clone)]
pub struct Anim {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<FrameInfo>,
}

fn u24(b: &[u8]) -> u32 {
    u32::from(b[0]) | u32::from(b[1]) << 8 | u32::from(b[2]) << 16
}

fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// チャンクを順に読む：(名前, 中身の範囲)。
fn chunks(bytes: &[u8], range: Range<usize>) -> Vec<([u8; 4], Range<usize>)> {
    let mut out = Vec::new();
    let mut pos = range.start;
    while pos + 8 <= range.end {
        let name = [bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]];
        let size = u32le(&bytes[pos + 4..]) as usize;
        let start = pos + 8;
        let Some(end) = start.checked_add(size).filter(|&e| e <= range.end) else {
            break; // 途中で切れている。
        };
        out.push((name, start..end));
        pos = end + (size & 1);
    }
    out
}

/// 入れ物を読み、フレームの一覧を作る。アニメーションでなければ None。
pub fn parse(bytes: &[u8]) -> Option<Anim> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let riff_end = (8 + u32le(&bytes[4..]) as usize).min(bytes.len());
    let top = chunks(bytes, 12..riff_end);
    let (_, vp8x) = top.iter().find(|(n, _)| n == b"VP8X")?;
    let v = &bytes[vp8x.clone()];
    if v.len() < 10 || v[0] & 0x02 == 0 {
        return None; // アニメーションの印が無い。
    }
    let width = u24(&v[4..]) + 1;
    let height = u24(&v[7..]) + 1;
    let mut frames = Vec::new();
    for (_, r) in top.iter().filter(|(n, _)| n == b"ANMF") {
        let h = &bytes[r.clone()];
        if h.len() < 16 {
            return None;
        }
        let x = u24(&h[0..]) * 2;
        let y = u24(&h[3..]) * 2;
        let w = u24(&h[6..]) + 1;
        let fh = u24(&h[9..]) + 1;
        if x + w > width || y + fh > height {
            return None;
        }
        let delay = normalize_delay(f64::from(u24(&h[12..])));
        let flags = h[15];
        let mut alpha = None;
        let mut image = None;
        for (name, cr) in chunks(bytes, r.start + 16..r.end) {
            match &name {
                b"ALPH" => alpha = Some(cr),
                b"VP8 " => image = Some((cr, false)),
                b"VP8L" => image = Some((cr, true)),
                _ => {}
            }
        }
        let (image, lossless) = image?;
        frames.push(FrameInfo {
            x,
            y,
            width: w,
            height: fh,
            delay,
            blend: flags & 0x02 == 0,
            dispose: flags & 0x01 != 0,
            alpha: if lossless { None } else { alpha },
            image,
            lossless,
        });
    }
    (!frames.is_empty()).then_some(Anim {
        width,
        height,
        frames,
    })
}

fn push_chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(name);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    if data.len() & 1 == 1 {
        out.push(0);
    }
}

/// 1枚のフレームの中身を、1枚の静止画の WebP に包み直してデコードする。
pub fn decode_frame(bytes: &[u8], f: &FrameInfo) -> Result<RgbaImage, String> {
    let mut body = Vec::with_capacity(f.image.len() + 64);
    body.extend_from_slice(b"WEBP");
    if let Some(alpha) = &f.alpha {
        let mut vp8x = [0u8; 10];
        vp8x[0] = 0x10; // 透明度あり
        vp8x[4..7].copy_from_slice(&(f.width - 1).to_le_bytes()[..3]);
        vp8x[7..10].copy_from_slice(&(f.height - 1).to_le_bytes()[..3]);
        push_chunk(&mut body, b"VP8X", &vp8x);
        push_chunk(&mut body, b"ALPH", &bytes[alpha.clone()]);
    }
    let name = if f.lossless { b"VP8L" } else { b"VP8 " };
    push_chunk(&mut body, name, &bytes[f.image.clone()]);
    let mut file = Vec::with_capacity(body.len() + 8);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);

    let mut dec = image_webp::WebPDecoder::new(Cursor::new(file)).map_err(|e| e.to_string())?;
    let (w, h) = dec.dimensions();
    if (w, h) != (f.width, f.height) {
        return Err("frame size mismatch".into());
    }
    let n = w as usize * h as usize;
    if dec.has_alpha() {
        let mut buf = vec![0; n * 4];
        dec.read_image(&mut buf).map_err(|e| e.to_string())?;
        RgbaImage::from_raw(w, h, buf).ok_or_else(|| "bad buffer".into())
    } else {
        let mut rgb = vec![0; n * 3];
        dec.read_image(&mut rgb).map_err(|e| e.to_string())?;
        let mut buf = Vec::with_capacity(n * 4);
        for p in rgb.as_chunks::<3>().0 {
            buf.extend_from_slice(&[p[0], p[1], p[2], 255]);
        }
        RgbaImage::from_raw(w, h, buf).ok_or_else(|| "bad buffer".into())
    }
}

/// 重ねる前の色の上に、透明度のある色を重ねる（どちらも乗算済みでない RGBA）。
fn blend(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let sa = u32::from(src[3]);
    if sa == 255 {
        return src;
    }
    if sa == 0 {
        return dst;
    }
    let da = u32::from(dst[3]) * (255 - sa) / 255;
    let a = sa + da;
    if a == 0 {
        return [0; 4];
    }
    let c = |i: usize| ((u32::from(src[i]) * sa + u32::from(dst[i]) * da + a / 2) / a) as u8;
    [c(0), c(1), c(2), a as u8]
}

/// キャンバスへの重ね合わせ（順番に行う部分）。
struct Compositor {
    canvas: RgbaImage,
    /// 前のフレームが「消去」なら、その範囲。
    clear: Option<(u32, u32, u32, u32)>,
}

impl Compositor {
    fn new(width: u32, height: u32) -> Self {
        Self {
            canvas: RgbaImage::new(width, height),
            clear: None,
        }
    }

    fn reset(&mut self) {
        self.canvas.fill(0);
        self.clear = None;
    }

    fn add(&mut self, f: &FrameInfo, frame: &RgbaImage) -> RgbaImage {
        let cw = self.canvas.width();
        let canvas = self.canvas.as_mut();
        if let Some((x, y, w, h)) = self.clear.take() {
            for row in y..y + h {
                let s = ((row * cw + x) * 4) as usize;
                canvas[s..s + w as usize * 4].fill(0);
            }
        }
        let src = frame.as_raw();
        for row in 0..f.height {
            let s = (row * f.width * 4) as usize;
            let d = (((f.y + row) * cw + f.x) * 4) as usize;
            let len = f.width as usize * 4;
            let (src_row, dst_row) = (&src[s..s + len], &mut canvas[d..d + len]);
            if f.blend {
                for (sp, dp) in src_row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(dst_row.as_chunks_mut::<4>().0)
                {
                    *dp = blend(*sp, *dp);
                }
            } else {
                dst_row.copy_from_slice(src_row);
            }
        }
        if f.dispose {
            self.clear = Some((f.x, f.y, f.width, f.height));
        }
        self.canvas.clone()
    }
}

/// 複数のスレッドでフレームの中身を先にデコードし、順番に重ねて渡す。
/// スレッドは周をまたいで先へ進むので、ループの継ぎ目でも待たない。
pub struct ParallelFrames {
    anim: Arc<Anim>,
    receivers: Vec<Receiver<Result<RgbaImage, String>>>,
    compositor: Compositor,
    /// 次に受け取るフレーム（周の中の番号）と、通し番号。
    index: usize,
    serial: usize,
}

impl ParallelFrames {
    pub fn start(bytes: Arc<Vec<u8>>, anim: Anim, threads: usize) -> Self {
        let anim = Arc::new(anim);
        let threads = threads.clamp(1, anim.frames.len());
        let mut receivers = Vec::with_capacity(threads);
        for w in 0..threads {
            // 1スレッドあたり1枚まで先に用意する（デコード中の1枚と合わせて2枚）。
            let (tx, rx): (SyncSender<_>, _) = sync_channel(1);
            receivers.push(rx);
            let (bytes, anim) = (bytes.clone(), anim.clone());
            std::thread::Builder::new()
                .name(format!("webp-decode-{w}"))
                .spawn(move || {
                    let n = anim.frames.len();
                    let mut serial = w;
                    loop {
                        let r = decode_frame(&bytes, &anim.frames[serial % n]);
                        if tx.send(r).is_err() {
                            return; // 再生をやめた。
                        }
                        serial += threads;
                    }
                })
                .expect("failed to spawn decode thread");
        }
        let compositor = Compositor::new(anim.width, anim.height);
        Self {
            anim,
            receivers,
            compositor,
            index: 0,
            serial: 0,
        }
    }

    /// 次のフレーム。周の終わりなら None を1度返し、次の呼び出しから2周目を最初から渡す。
    pub fn next_frame(&mut self) -> Option<Result<(RgbaImage, Duration), String>> {
        if self.index == self.anim.frames.len() {
            self.index = 0;
            self.compositor.reset();
            return None;
        }
        let rx = &self.receivers[self.serial % self.receivers.len()];
        let frame = match rx.recv() {
            Ok(Ok(f)) => f,
            Ok(Err(e)) => return Some(Err(e)),
            Err(_) => return Some(Err("decode thread stopped".into())),
        };
        let info = &self.anim.frames[self.index];
        let image = self.compositor.add(info, &frame);
        self.index += 1;
        self.serial += 1;
        Some(Ok((image, info.delay)))
    }
}

/// デコードに使うスレッドの数：表示と再生のぶんを1つ残す。
pub fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .saturating_sub(1)
        .clamp(1, 8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::AnimationDecoder;
    use image::codecs::webp::WebPDecoder;

    /// 手作りの ANMF を持つアニメーション WebP（中身は可逆の 1 フレーム WebP から取る）。
    fn build_anim(frames: &[(RgbaImage, u32, u32, bool, bool)], w: u32, h: u32) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(b"WEBP");
        let mut vp8x = [0u8; 10];
        vp8x[0] = 0x02 | 0x10;
        vp8x[4..7].copy_from_slice(&(w - 1).to_le_bytes()[..3]);
        vp8x[7..10].copy_from_slice(&(h - 1).to_le_bytes()[..3]);
        push_chunk(&mut body, b"VP8X", &vp8x);
        push_chunk(&mut body, b"ANIM", &[0, 0, 0, 0, 0, 0]);
        for (img, x, y, blend, dispose) in frames {
            let mut still = Vec::new();
            image_webp::WebPEncoder::new(&mut still)
                .encode(
                    img.as_raw(),
                    img.width(),
                    img.height(),
                    image_webp::ColorType::Rgba8,
                )
                .unwrap();
            // 1枚の WebP の中の VP8L チャンク
            let vp8l = chunks(&still, 12..still.len())
                .into_iter()
                .find(|(n, _)| n == b"VP8L")
                .unwrap()
                .1;
            let mut anmf = Vec::new();
            anmf.extend_from_slice(&(x / 2).to_le_bytes()[..3]);
            anmf.extend_from_slice(&(y / 2).to_le_bytes()[..3]);
            anmf.extend_from_slice(&(img.width() - 1).to_le_bytes()[..3]);
            anmf.extend_from_slice(&(img.height() - 1).to_le_bytes()[..3]);
            anmf.extend_from_slice(&50u32.to_le_bytes()[..3]);
            anmf.push(if *blend { 0 } else { 2 } | u8::from(*dispose));
            push_chunk(&mut anmf, b"VP8L", &still[vp8l]);
            push_chunk(&mut body, b"ANMF", &anmf);
        }
        let mut file = b"RIFF".to_vec();
        file.extend_from_slice(&(body.len() as u32).to_le_bytes());
        file.extend_from_slice(&body);
        file
    }

    #[test]
    fn matches_single_threaded_decoder() {
        use image::Rgba;
        let red = RgbaImage::from_pixel(8, 8, Rgba([255, 0, 0, 255]));
        let half = RgbaImage::from_pixel(4, 4, Rgba([0, 0, 255, 128]));
        let green = RgbaImage::from_pixel(4, 2, Rgba([0, 255, 0, 255]));
        let bytes = build_anim(
            &[
                (red, 0, 0, false, false),
                (half, 2, 2, true, true),
                (green, 4, 4, true, false),
            ],
            8,
            8,
        );
        let reference: Vec<RgbaImage> = WebPDecoder::new(Cursor::new(bytes.clone()))
            .unwrap()
            .into_frames()
            .map(|f| f.unwrap().into_buffer())
            .collect();
        assert_eq!(reference.len(), 3);
        let anim = parse(&bytes).unwrap();
        let mut par = ParallelFrames::start(Arc::new(bytes), anim, 2);
        // 2周ぶん、1スレッドの結果と（丸めの差 1 以内で）同じになる。
        for _ in 0..2 {
            for r in &reference {
                let (img, delay) = par.next_frame().unwrap().unwrap();
                assert_eq!(delay, Duration::from_millis(50));
                for (a, b) in img.pixels().zip(r.pixels()) {
                    for i in 0..4 {
                        assert!(a.0[i].abs_diff(b.0[i]) <= 1, "{a:?} {b:?}");
                    }
                }
            }
            assert!(par.next_frame().is_none());
        }
    }

    #[test]
    fn not_animated_is_none() {
        let mut still = Vec::new();
        image_webp::WebPEncoder::new(&mut still)
            .encode(&[0; 16], 2, 2, image_webp::ColorType::Rgba8)
            .unwrap();
        assert!(parse(&still).is_none());
    }
}
