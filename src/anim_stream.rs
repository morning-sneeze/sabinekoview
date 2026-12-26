//! 長いアニメーションの再生：全フレームを展開して持つ代わりに、再生しながら順に読む。
//!
//! 別スレッドでファイルの中身からフレームを順にデコードし、数枚先までを用意して渡す。
//! 最初のフレームはすぐ表示できるので、開くのを待たせない。
//! 1周目のフレームは上限（`CACHE_BYTES`）までは覚えておき、2周目から使い回す。
//! 上限を超える長さなら毎周読み直すので、どんなに長いアニメーションでも最後まで再生できる。
//!
//! 読むのが間に合わないときの動きは2通り（シート No.23）。
//! - 全フレームを表示（既定）：そのフレームを待ってから進める。再生は遅れるが、1枚も飛ばさない。
//! - 時間を優先：表示が間に合わないフレームは飛ばし、再生の時間を合わせる。
//!   GIF・WebP・APNG のフレームは前のフレームに重ねて作るので、デコード（重ね合わせ）は飛ばせない。
//!   飛ばせるのは、そのあとの表示用の準備（縮小の段の作成・回転）と GPU への転送。

use std::io::Cursor;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

use egui::ColorImage;
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, Frames, RgbaImage};

use crate::decode::normalize_delay;
use crate::webp_anim::{self, ParallelFrames};
use crate::{frame_count, jxl};

/// 先に用意しておくフレームの数。
const READ_AHEAD: usize = 4;
/// 1周目に読んだフレームを覚えておく上限（バイト）。超える長さのアニメーションは、毎周読み直す。
const CACHE_BYTES: usize = 512 << 20;
/// 時間を優先するときでも、この間隔より長く表示が止まらないよう、遅れていても1枚は渡す。
/// （デコードそのものが追いつかない重い画像で、画面が止まったままにならないように。）
const MAX_SKIP_GAP: Duration = Duration::from_millis(250);
/// 次のフレームの時刻が、表示間隔よりこれ以上先なら、待たずに数え直す。
const RESYNC_SLACK: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimKind {
    Gif,
    WebP,
    Apng,
    Jxl,
}

/// 再生しながら読むための、ファイルの中身。
#[derive(Clone)]
pub struct AnimSource {
    pub bytes: Arc<Vec<u8>>,
    pub kind: AnimKind,
    /// 全体のフレーム数。もう分かっているときだけ入れる（None なら、再生を始めるときに数える）。
    pub frame_count: Option<usize>,
}

impl AnimSource {
    pub fn new(bytes: Arc<Vec<u8>>, kind: AnimKind) -> Self {
        Self {
            bytes,
            kind,
            frame_count: None,
        }
    }

    /// 全体のフレーム数を、ファイルの構造から数える（画素は展開しない）。
    fn count_frames(&self) -> Option<usize> {
        match self.kind {
            AnimKind::Gif => frame_count::gif(&self.bytes),
            AnimKind::Apng => frame_count::apng(&self.bytes),
            AnimKind::WebP => webp_anim::parse(&self.bytes).map(|a| a.frames.len()),
            // 数えるには開く必要があるので、開いた側（`decode`）が入れておく。
            AnimKind::Jxl => None,
        }
    }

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
            AnimKind::Jxl => return Err("not read by the image crate".into()),
        })
    }
}

/// 1周ずつフレームを読むもの。WebP は複数のスレッドで読む（`webp_anim`）。
enum Reader {
    Image(Frames<'static>),
    Webp(ParallelFrames),
    Jxl(jxl::Frames),
}

impl Reader {
    fn new(source: &AnimSource) -> Result<Self, String> {
        if source.kind == AnimKind::WebP
            && let Some(anim) = webp_anim::parse(&source.bytes)
        {
            return Ok(Self::Webp(ParallelFrames::start(
                source.bytes.clone(),
                anim,
                webp_anim::default_threads(),
            )));
        }
        if source.kind == AnimKind::Jxl {
            return jxl::Frames::new(&source.bytes).map(Self::Jxl);
        }
        source.frames().map(Self::Image)
    }

    /// 次のフレーム。周の終わりは None。
    fn next_frame(&mut self) -> Option<Result<(RgbaImage, Duration), String>> {
        match self {
            Self::Image(frames) => Some(frames.next()?.map_err(|e| e.to_string()).map(|f| {
                let (n, d) = f.delay().numer_denom_ms();
                (f.into_buffer(), normalize_delay(n as f64 / d.max(1) as f64))
            })),
            Self::Webp(p) => p.next_frame(),
            Self::Jxl(f) => f.next_frame(),
        }
    }
}

/// 読み込み（デコードと重ね合わせ）を先に進めるスレッドを立てる。
/// 1周ごとに、フレームを順に送ったあと None を送る。
fn spawn_reader(source: AnimSource, sh: Arc<Shared>) -> Receiver<Option<(RgbaImage, Duration)>> {
    let (tx, rx) = sync_channel(2);
    std::thread::Builder::new()
        .name("anim-read".into())
        .spawn(move || {
            let mut reader: Option<Reader> = None;
            loop {
                // GIF・APNG は周ごとに読み直す。WebP のスレッドは周をまたいで先へ進む。
                if !matches!(reader, Some(Reader::Webp(_))) {
                    reader = Reader::new(&source).ok();
                }
                let Some(frames) = reader.as_mut() else {
                    return;
                };
                loop {
                    let t = Instant::now();
                    match frames.next_frame() {
                        Some(Ok(f)) => {
                            add_average(&sh.decode_us, t.elapsed());
                            if tx.send(Some(f)).is_err() {
                                return; // 再生をやめた。
                            }
                        }
                        // 途中で壊れていたら、そこまでを1周とみなす（次の周は最初から読み直す）。
                        Some(Err(_)) => {
                            reader = None;
                            break;
                        }
                        None => break,
                    }
                }
                if tx.send(None).is_err() {
                    return;
                }
            }
        })
        .expect("failed to spawn animation reader");
    rx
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
    /// 再生を始めてから、このフレームを出す時刻まで（周をまたいで足していく）。
    pub offset: Duration,
    /// 表示用の段（`LoadedImage` のテクスチャと同じ並び）。
    pub images: Vec<ColorImage>,
    pub delay: Duration,
}

/// 再生しながら読むスレッドとの窓口。落とすとスレッドも止まる。
pub struct AnimStream {
    rx: Receiver<StreamFrame>,
    shared: Arc<Shared>,
    /// 受け取ったが、まだ出す時刻になっていないフレーム（時間を優先するとき）。
    pending: Option<StreamFrame>,
    /// 最後に表示したフレームの再生位置。別の画像から戻ってきたとき、ここから数え直す。
    shown_offset: Duration,
    /// 最初から読み直すときのための、元の中身と準備のしかた。
    source: AnimSource,
    ctx: egui::Context,
    prepare: Prepare,
}

/// フレームを表示用の段に変える関数。
type Prepare = Arc<dyn Fn(RgbaImage) -> Vec<ColorImage> + Send + Sync>;

/// 読むスレッドと分け合う状態。
struct Shared {
    /// 全体のフレーム数。1周読み終えるまでは、先に数えた数（数えられなければ 0）。
    total: AtomicUsize,
    /// 遅れたフレームを飛ばして、時間を優先する。
    keep_time: AtomicBool,
    /// 再生の基準の時刻（`offset` が 0 のフレームを出した、とみなす時刻）。表示が始まるまでは None。
    start: Mutex<Option<Instant>>,
    /// 1枚あたりの時間の移動平均（マイクロ秒）：デコード、表示用の準備、指定の表示間隔。
    decode_us: AtomicU64,
    prepare_us: AtomicU64,
    delay_us: AtomicU64,
    /// 1周目を覚えきって、2周目から使い回している。
    cached: AtomicBool,
}

/// 再生の速さを調べるための数字（ステータスバーに出す）。
#[derive(Debug, Clone, Copy)]
pub struct StreamStats {
    pub decode: Duration,
    pub prepare: Duration,
    pub delay: Duration,
    pub cached: bool,
}

/// 移動平均に1つ足す（最初の値はそのまま入れる）。
fn add_average(avg: &AtomicU64, value: Duration) {
    let v = value.as_micros() as u64;
    let old = avg.load(Ordering::Relaxed);
    let new = if old == 0 { v } else { (old * 7 + v) / 8 };
    avg.store(new.max(1), Ordering::Relaxed);
}

impl Shared {
    fn start(&self) -> Option<Instant> {
        *self.start.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// 時間を優先するときの、次に表示するもの。
pub enum Due {
    /// 今出すフレーム（間に合わなかったフレームは飛ばしてある）。
    Show(StreamFrame),
    /// 次のフレームはこの時刻に出す。
    At(Instant),
    /// まだ読めていない（読めたらスレッドが描き直しを頼む）。
    NotReady,
    /// 読み終えて止まった。
    Finished,
}

impl AnimStream {
    /// 読み始める。最初のフレームは表示済みとみなし、1周目は2枚目から渡す。
    /// `first` があれば、代わりにそのフレームから渡す（前に見ていたところから続けるとき）。
    /// `prepare` はフレームを表示用の段に変える（回転・縮小の段の作成など）。
    pub fn start<F>(
        source: AnimSource,
        ctx: egui::Context,
        first: Option<usize>,
        prepare: F,
    ) -> Self
    where
        F: Fn(RgbaImage) -> Vec<ColorImage> + Send + Sync + 'static,
    {
        Self::start_with(source, ctx, Arc::new(prepare), first.unwrap_or(1))
    }

    /// 最初から読み直す（前のフレームへ戻るとき）。`first` 番目のフレームから渡す（0 が最初）。
    pub fn restart(&self, first: usize) -> Self {
        // 全体のフレーム数は、分かっていれば引き継ぐ（最後のフレームへ戻るときに使う）。
        let source = AnimSource {
            frame_count: self.total(),
            ..self.source.clone()
        };
        let s = Self::start_with(source, self.ctx.clone(), self.prepare.clone(), first);
        s.set_keep_time(false);
        s
    }

    fn start_with(source: AnimSource, ctx: egui::Context, prepare: Prepare, first: usize) -> Self {
        let (src, ctx2, prep) = (source.clone(), ctx.clone(), prepare.clone());
        // 全体の数を最初から表示する。覚えきれない長さかも最初の1枚で判断でき、無駄に覚えない。
        let expected_frames = source.frame_count.or_else(|| source.count_frames());
        let (tx, rx) = sync_channel::<StreamFrame>(READ_AHEAD);
        let shared = Arc::new(Shared {
            total: AtomicUsize::new(expected_frames.unwrap_or(0)),
            keep_time: AtomicBool::new(false),
            start: Mutex::new(None),
            decode_us: AtomicU64::new(0),
            prepare_us: AtomicU64::new(0),
            delay_us: AtomicU64::new(0),
            cached: AtomicBool::new(false),
        });
        let sh = shared.clone();
        std::thread::Builder::new()
            .name("anim-stream".into())
            .spawn(move || {
                // 再生の位置（周をまたいで足していく）と、最後に渡した時刻。
                let mut offset = Duration::ZERO;
                let mut last_sent = Instant::now();
                // 時間を優先していて、このフレームを出す前に次のフレームの時刻が来ているなら飛ばす。
                let late = |offset: Duration, delay: Duration, last_sent: Instant| {
                    if !sh.keep_time.load(Ordering::Relaxed) {
                        return false;
                    }
                    let now = Instant::now();
                    sh.start().is_some_and(|s| {
                        s + offset + delay <= now && now - last_sent < MAX_SKIP_GAP
                    })
                };
                // 1周目に読んだフレームを、上限までは覚えておく。2周目からはデコードせずに使い回す。
                let mut cache: Option<Vec<StreamFrame>> = Some(Vec::new());
                let mut cache_bytes = 0usize;
                let mut first_pass = true;
                // 読み込み（デコードと重ね合わせ）は別のスレッドで先に進め、ここでは表示用の
                // 準備だけをする。2つが同時に進むので、1枚あたりの時間は合計でなく大きいほうになる。
                let mut produced: Option<Receiver<Option<(RgbaImage, Duration)>>> = None;
                loop {
                    if !first_pass && let Some(frames) = &cache {
                        for f in frames {
                            let at = offset;
                            offset += f.delay;
                            if late(at, f.delay, last_sent) {
                                continue;
                            }
                            let copy = StreamFrame {
                                index: f.index,
                                offset: at,
                                images: f.images.clone(),
                                delay: f.delay,
                            };
                            if tx.send(copy).is_err() {
                                return;
                            }
                            last_sent = Instant::now();
                            ctx.request_repaint();
                        }
                        continue;
                    }
                    let frames =
                        produced.get_or_insert_with(|| spawn_reader(source.clone(), sh.clone()));
                    let mut count = 0;
                    loop {
                        let (frame, delay) = match frames.recv() {
                            Ok(Some(f)) => f,
                            Ok(None) => break, // 周の終わり
                            Err(_) => return,  // 読めない
                        };
                        let index = count;
                        count += 1;
                        add_average(&sh.delay_us, delay);
                        let at = offset;
                        offset += delay;
                        // 間に合わないフレームは渡さない。1周目を覚えている途中なら、2周目から
                        // 使い回せるよう準備だけはして覚える（覚えないなら準備ごと飛ばす）。
                        let late_now = !(first_pass && index == 0) && late(at, delay, last_sent);
                        // 渡し始めるフレームより前。重ね合わせのため、読むことは飛ばせない。
                        let before_first = first_pass && index < first;
                        if (late_now || before_first) && cache.is_none() {
                            continue;
                        }
                        let t = Instant::now();
                        let f = StreamFrame {
                            index,
                            offset: at,
                            images: prepare(frame),
                            delay,
                        };
                        add_average(&sh.prepare_us, t.elapsed());
                        if let Some(c) = &mut cache {
                            let bytes =
                                f.images.iter().map(|i| i.pixels().len() * 4).sum::<usize>();
                            cache_bytes += bytes;
                            let too_long = expected_frames
                                .is_some_and(|n| n.saturating_mul(bytes) > CACHE_BYTES);
                            if cache_bytes > CACHE_BYTES || too_long {
                                cache = None; // 長すぎるので、毎周デコードする。
                            } else {
                                c.push(StreamFrame {
                                    index,
                                    offset: Duration::ZERO,
                                    images: f.images.clone(),
                                    delay,
                                });
                            }
                        }
                        if late_now || before_first {
                            continue;
                        }
                        if tx.send(f).is_err() {
                            return; // 画像を閉じた。
                        }
                        last_sent = Instant::now();
                        ctx.request_repaint();
                    }
                    if first_pass {
                        sh.total.store(count, Ordering::Relaxed);
                        sh.cached.store(cache.is_some(), Ordering::Relaxed);
                        first_pass = false;
                        if cache.is_some() {
                            produced = None; // 覚えたので、もう読まない（読むスレッドも止まる）。
                        }
                    }
                    if count <= 1 {
                        return;
                    }
                }
            })
            .expect("failed to spawn animation thread");
        Self {
            rx,
            shared,
            pending: None,
            shown_offset: Duration::ZERO,
            source: src,
            ctx: ctx2,
            prepare: prep,
        }
    }

    /// 遅れたフレームを飛ばして時間を優先するか。いつ切り替えてもよい。
    pub fn set_keep_time(&self, on: bool) {
        self.shared.keep_time.store(on, Ordering::Relaxed);
    }

    /// `offset` のフレームを `at` に出した（出す）ことを伝え、再生の基準の時刻を合わせる。
    /// 全フレームを表示するときは、表示するたびに呼んで、遅れた分だけ基準をずらす。
    pub fn sync(&self, offset: Duration, at: Instant) {
        let start = at.checked_sub(offset).unwrap_or(at);
        *self.shared.start.lock().unwrap_or_else(|e| e.into_inner()) = Some(start);
    }

    /// 表示を再開する（開いた・別の画像から戻ってきた）：最後に表示したフレームを `at` に
    /// 出したとみなして、再生の時刻を数え直す。隠れていた間の分は進めない。
    pub fn resume(&self, at: Instant) {
        self.sync(self.shown_offset, at);
    }

    /// 時間を優先するとき：今出すべきフレームを返す。出す時刻を過ぎたフレームがいくつもあれば、
    /// 最後のものだけを返す（それより前は飛ばす）。
    pub fn next_due(&mut self, now: Instant) -> Due {
        let Some(start) = self.shared.start() else {
            return Due::NotReady;
        };
        let mut latest = None;
        loop {
            let f = match self.pending.take() {
                Some(f) => f,
                None => match self.rx.try_recv() {
                    Ok(f) => f,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        return latest.map_or(Due::Finished, Due::Show);
                    }
                },
            };
            let due = start + f.offset;
            // 隠れている間に先へ読み進んだフレームなど、ずっと先の時刻のものは、待たずに
            // ここから数え直す（待つと、その間アニメーションが止まって見える）。
            if latest.is_none() && due > now + f.delay + RESYNC_SLACK {
                self.sync(f.offset, now);
                return self.next_due(now);
            }
            if due > now {
                self.pending = Some(f);
                break;
            }
            latest = Some(f);
        }
        match (latest, &self.pending) {
            (Some(f), _) => {
                self.shown_offset = f.offset;
                Due::Show(f)
            }
            (None, Some(p)) => Due::At(start + p.offset),
            (None, None) => Due::NotReady,
        }
    }

    /// 次に出すフレームの時刻（受け取ってあれば）。
    pub fn pending_due(&self) -> Option<Instant> {
        Some(self.shared.start()? + self.pending.as_ref()?.offset)
    }

    /// 次のフレームが用意できるまで、`timeout` まで待つ。用意できたか。
    pub fn wait_ready(&mut self, timeout: Duration) -> bool {
        if self.pending.is_none() {
            self.pending = self.rx.recv_timeout(timeout).ok();
        }
        self.pending.is_some()
    }

    /// 次のフレームを受け取ってある。
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// まだ1枚も渡していない（最初のフレームを出したまま）。
    pub fn is_untouched(&self) -> bool {
        self.shown_offset.is_zero()
    }

    /// 次のフレームが用意できていれば受け取る。`Err(true)` は読み終えて止まったこと。
    pub fn try_next(&mut self) -> Result<StreamFrame, bool> {
        let f = match self.pending.take() {
            Some(f) => Ok(f),
            None => self.try_recv(),
        };
        if let Ok(f) = &f {
            self.shown_offset = f.offset;
        }
        f
    }

    fn try_recv(&self) -> Result<StreamFrame, bool> {
        match self.rx.try_recv() {
            Ok(f) => Ok(f),
            Err(TryRecvError::Empty) => Err(false),
            Err(TryRecvError::Disconnected) => Err(true),
        }
    }

    /// 1枚あたりのデコード・準備の時間と、指定の表示間隔（まだ測れていなければ None）。
    pub fn stats(&self) -> Option<StreamStats> {
        let us = |a: &AtomicU64| Duration::from_micros(a.load(Ordering::Relaxed));
        let sh = &self.shared;
        (sh.decode_us.load(Ordering::Relaxed) > 0).then(|| StreamStats {
            decode: us(&sh.decode_us),
            prepare: us(&sh.prepare_us),
            delay: us(&sh.delay_us),
            cached: sh.cached.load(Ordering::Relaxed),
        })
    }

    /// 全体のフレーム数（分からなければ None）。
    pub fn total(&self) -> Option<usize> {
        match self.shared.total.load(Ordering::Relaxed) {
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
        let source = AnimSource::new(Arc::new(gif(5)), AnimKind::Gif);
        let mut stream = AnimStream::start(source, egui::Context::default(), None, |img| {
            vec![ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.as_raw(),
            )]
        });
        // 全体の数は、読み終える前から分かる。
        assert_eq!(stream.total(), Some(5));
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

        // 読み直すと、最初のフレームから渡す。
        let mut again = stream.restart(0);
        let mut seen = Vec::new();
        while seen.len() < 6 {
            match again.try_next() {
                Ok(f) => seen.push(f.index),
                Err(false) => std::thread::sleep(Duration::from_millis(1)),
                Err(true) => panic!("止まってはいけない"),
            }
        }
        assert_eq!(seen, [0, 1, 2, 3, 4, 0]);
    }

    /// 途中のフレームが壊れていて、先に数えた数まで読めないときは、読めた数に直す。
    #[test]
    fn total_is_corrected_after_the_first_loop() {
        let mut source = AnimSource::new(Arc::new(gif(5)), AnimKind::Gif);
        source.frame_count = Some(8);
        let mut stream = AnimStream::start(source, egui::Context::default(), None, solid);
        let mut seen = 0;
        while seen < 5 {
            assert!(stream.wait_ready(Duration::from_secs(5)));
            stream.try_next().ok().unwrap();
            seen += 1;
        }
        assert_eq!(stream.total(), Some(5));
    }

    /// 見ていたところから続ける。無い番号（ファイルが短くなった）なら、最初から渡す。
    #[test]
    fn starts_from_the_given_frame() {
        for (first, expected) in [(3, [3, 4, 0, 1]), (4, [4, 0, 1, 2]), (9, [0, 1, 2, 3])] {
            let source = AnimSource::new(Arc::new(gif(5)), AnimKind::Gif);
            let mut stream =
                AnimStream::start(source, egui::Context::default(), Some(first), solid);
            assert!(stream.is_untouched());
            let mut seen = Vec::new();
            for _ in 0..4 {
                assert!(stream.wait_ready(Duration::from_secs(5)));
                let f = stream.try_next().ok().unwrap();
                assert_eq!(f.images[0].pixels()[0].r(), f.index as u8 * 10);
                seen.push(f.index);
            }
            assert_eq!(seen, expected);
        }
    }

    fn solid(img: RgbaImage) -> Vec<ColorImage> {
        vec![ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        )]
    }

    #[test]
    fn keep_time_skips_late_frames() {
        let source = AnimSource::new(Arc::new(gif(5)), AnimKind::Gif);
        // 再生の基準を 1 秒前にして、はじめから大きく遅れている状態を作る。
        let mut stream = AnimStream::start(source, egui::Context::default(), None, solid);
        stream.set_keep_time(true);
        let now = Instant::now();
        stream.sync(Duration::from_millis(1000), now);
        std::thread::sleep(Duration::from_millis(100));
        // 1000ms 経過 = 20 フレーム目あたり。遅れたフレームはまとめて飛ばし、最後の1枚だけを出す。
        let mut shown = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        while shown.len() < 3 && Instant::now() < deadline {
            match stream.next_due(Instant::now()) {
                Due::Show(f) => shown.push(f.offset),
                Due::At(_) | Due::NotReady => std::thread::sleep(Duration::from_millis(2)),
                Due::Finished => panic!("止まってはいけない"),
            }
        }
        assert_eq!(shown.len(), 3);
        // 最初に出たフレームは、すでに基準から 1 秒以上たった位置のもの（それより前は飛ばした）。
        assert!(shown[0] >= Duration::from_millis(900), "{:?}", shown);
        // そのあとは時刻どおりに 1 枚ずつ進む。
        assert!(shown.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn wait_mode_never_skips() {
        let source = AnimSource::new(Arc::new(gif(5)), AnimKind::Gif);
        let mut stream = AnimStream::start(source, egui::Context::default(), None, solid);
        // 時間を優先しないなら、大きく遅れていても1枚も飛ばさない。
        stream.sync(Duration::from_secs(10), Instant::now());
        let mut seen = Vec::new();
        while seen.len() < 6 {
            match stream.try_next() {
                Ok(f) => seen.push(f.index),
                Err(false) => std::thread::sleep(Duration::from_millis(1)),
                Err(true) => panic!("止まってはいけない"),
            }
        }
        assert_eq!(seen, [1, 2, 3, 4, 0, 1]);
    }

    #[test]
    fn resumes_after_being_hidden() {
        let source = AnimSource::new(Arc::new(gif(5)), AnimKind::Gif);
        let mut stream = AnimStream::start(source, egui::Context::default(), None, solid);
        stream.set_keep_time(true);
        stream.sync(Duration::ZERO, Instant::now());
        // 別の画像を見ている間（表示されないまま）、読むスレッドは先へ進む。
        std::thread::sleep(Duration::from_millis(1500));
        // 戻ってきたら、すぐにまた動き出す（先へ進んだ分を待たない）。
        stream.resume(Instant::now());
        let deadline = Instant::now() + Duration::from_millis(400);
        let mut shown = 0;
        while Instant::now() < deadline {
            if let Due::Show(_) = stream.next_due(Instant::now()) {
                shown += 1;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(shown >= 3, "shown {shown}");
    }
}
