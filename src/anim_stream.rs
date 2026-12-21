//! 長いアニメーションの再生：全フレームを展開して持つ代わりに、再生しながら順に読む。
//!
//! 別スレッドでファイルの中身からフレームを順にデコードし、数枚先までを用意して渡す。
//! 最初のフレームはすぐ表示できるので、開くのを待たせない。
//! 1周目のフレームは上限（`CACHE_BYTES`）までは覚えておき、2周目から使い回す。
//! 上限を超える長さなら毎周読み直すので、どんなに長いアニメーションでも最後まで再生できる。

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::Duration;

use egui::ColorImage;
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, Frames, RgbaImage};

use crate::decode::normalize_delay;

/// 先に用意しておくフレームの数。
const READ_AHEAD: usize = 4;
/// 1周目に読んだフレームを覚えておく上限（バイト）。超える長さのアニメーションは、毎周読み直す。
const CACHE_BYTES: usize = 512 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimKind {
    Gif,
    WebP,
    Apng,
}

/// 再生しながら読むための、ファイルの中身。
#[derive(Clone)]
pub struct AnimSource {
    pub bytes: Arc<Vec<u8>>,
    pub kind: AnimKind,
}

impl AnimSource {
    /// 最初のフレームから順に読む。
    pub fn frames(&self) -> Result<Frames<'static>, String> {
        let cursor = Cursor::new(ArcBytes(self.bytes.clone()));
        let e = |e: image::ImageError| e.to_string();
        Ok(match self.kind {
            AnimKind::Gif => GifDecoder::new(cursor).map_err(e)?.into_frames(),
            AnimKind::WebP => WebPDecoder::new(cursor).map_err(e)?.into_frames(),
            AnimKind::Apng => PngDecoder::new(cursor)
                .map_err(e)?
                .apng()
                .map_err(e)?
                .into_frames(),
        })
    }
}

/// `Arc<Vec<u8>>` をデコーダーに渡すための包み。
struct ArcBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for ArcBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// 表示の準備ができた1枚のフレーム。
pub struct StreamFrame {
    /// アニメーションの中の番号（0 から）。
    pub index: usize,
    /// 表示用の段（`LoadedImage` のテクスチャと同じ並び）。
    pub images: Vec<ColorImage>,
    pub delay: Duration,
}

/// 再生しながら読むスレッドとの窓口。落とすとスレッドも止まる。
pub struct AnimStream {
    rx: Receiver<StreamFrame>,
    /// 全体のフレーム数。1周読み終わるまでは 0（分からない）。
    total: Arc<AtomicUsize>,
}

impl AnimStream {
    /// 読み始める。最初のフレームは表示済みとみなし、1周目は2枚目から渡す。
    /// `prepare` はフレームを表示用の段に変える（回転・縮小の段の作成など）。
    pub fn start<F>(source: AnimSource, ctx: egui::Context, prepare: F) -> Self
    where
        F: Fn(RgbaImage) -> Vec<ColorImage> + Send + 'static,
    {
        let (tx, rx) = sync_channel::<StreamFrame>(READ_AHEAD);
        let total = Arc::new(AtomicUsize::new(0));
        let total_w = total.clone();
        std::thread::Builder::new()
            .name("anim-stream".into())
            .spawn(move || {
                // 1周目に読んだフレームを、上限までは覚えておく。2周目からはデコードせずに使い回す。
                let mut cache: Option<Vec<StreamFrame>> = Some(Vec::new());
                let mut cache_bytes = 0usize;
                let mut first_pass = true;
                loop {
                    if !first_pass && let Some(frames) = &cache {
                        for f in frames {
                            let copy = StreamFrame {
                                index: f.index,
                                images: f.images.clone(),
                                delay: f.delay,
                            };
                            if tx.send(copy).is_err() {
                                return;
                            }
                            ctx.request_repaint();
                        }
                        continue;
                    }
                    let Ok(frames) = source.frames() else { return };
                    let mut count = 0;
                    for frame in frames {
                        // 途中で壊れていたら、そこまでを1周とみなす。
                        let Ok(frame) = frame else { break };
                        let index = count;
                        count += 1;
                        let (n, d) = frame.delay().numer_denom_ms();
                        let delay = normalize_delay(n as f64 / d.max(1) as f64);
                        let f = StreamFrame {
                            index,
                            images: prepare(frame.into_buffer()),
                            delay,
                        };
                        if let Some(c) = &mut cache {
                            cache_bytes +=
                                f.images.iter().map(|i| i.pixels().len() * 4).sum::<usize>();
                            if cache_bytes > CACHE_BYTES {
                                cache = None; // 長すぎるので、毎周デコードする。
                            } else {
                                c.push(StreamFrame {
                                    index,
                                    images: f.images.clone(),
                                    delay,
                                });
                            }
                        }
                        // 最初のフレームは表示済みなので、1周目は送らない。
                        if first_pass && index == 0 {
                            continue;
                        }
                        if tx.send(f).is_err() {
                            return; // 画像を閉じた。
                        }
                        ctx.request_repaint();
                    }
                    if first_pass {
                        total_w.store(count, Ordering::Relaxed);
                        first_pass = false;
                    }
                    if count <= 1 {
                        return;
                    }
                }
            })
            .expect("failed to spawn animation thread");
        Self { rx, total }
    }

    /// 次のフレームが用意できていれば受け取る。`Err(true)` は読み終えて止まったこと。
    pub fn try_next(&self) -> Result<StreamFrame, bool> {
        match self.rx.try_recv() {
            Ok(f) => Ok(f),
            Err(TryRecvError::Empty) => Err(false),
            Err(TryRecvError::Disconnected) => Err(true),
        }
    }

    /// 全体のフレーム数（分からなければ None）。
    pub fn total(&self) -> Option<usize> {
        match self.total.load(Ordering::Relaxed) {
            0 => None,
            n => Some(n),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba};

    fn gif(n: u8) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut buf);
            enc.set_repeat(Repeat::Infinite).unwrap();
            for i in 0..n {
                let img = RgbaImage::from_pixel(4, 4, Rgba([i * 10, 0, 0, 255]));
                enc.encode_frame(Frame::from_parts(
                    img,
                    0,
                    0,
                    Delay::from_numer_denom_ms(50, 1),
                ))
                .unwrap();
            }
        }
        buf
    }

    #[test]
    fn streams_all_frames_and_loops() {
        let source = AnimSource {
            bytes: Arc::new(gif(5)),
            kind: AnimKind::Gif,
        };
        let stream = AnimStream::start(source, egui::Context::default(), |img| {
            vec![ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.as_raw(),
            )]
        });
        let mut seen = Vec::new();
        while seen.len() < 9 {
            match stream.try_next() {
                Ok(f) => {
                    assert_eq!(f.delay, Duration::from_millis(50));
                    assert_eq!(f.images[0].pixels()[0].r(), f.index as u8 * 10);
                    seen.push(f.index);
                }
                Err(false) => std::thread::sleep(Duration::from_millis(1)),
                Err(true) => panic!("止まってはいけない"),
            }
        }
        // 1周目は2枚目から、2周目は最初から。
        assert_eq!(seen, [1, 2, 3, 4, 0, 1, 2, 3, 4]);
        assert_eq!(stream.total(), Some(5));
    }
}
