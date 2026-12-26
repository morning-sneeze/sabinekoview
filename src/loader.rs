//! 画像の読み込み（別スレッド）と、表示用の縮小画像の段の作成。
//! 表示するファイルを最優先で読み、並行して前後のファイルを先読みする。
//! 画面の大きさに合わせた高画質の縮小もここで済ませ、送った瞬間に仕上がった画像を出せるようにする。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use egui::{ColorImage, TextureHandle, TextureOptions};
use image::RgbaImage;

use crate::anim_stream::{AnimSource, AnimStream};
use crate::decode;
use crate::manga::Join;
use crate::resample::{BandResizer, Params};
use crate::scaler::{self, ScaleKey, Scaled, Source};
use crate::source;
use crate::view::RotateOption;

/// デコードして向きを直し、縮めた段まで作ったもの。あとはテクスチャにするだけ。
struct Prepared {
    /// levels[0] が原寸。
    levels: Vec<Arc<RgbaImage>>,
    /// 拡大縮小エンジンの元。
    source: Source,
    quarter_turns: u8,
    opaque: bool,
    format: String,
    truncated: bool,
    delay: Duration,
    animation: Option<AnimSource>,
    bits_per_pixel: u16,
    /// 見開きの相手が読めず、1枚だけになった。
    partner_failed: bool,
    /// ここまでにかかった時間。
    time: Duration,
}

/// 読み終えた画像の画素。GPU の準備ができる前に、仮の表示をするのに使う。
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Picture {
    pub path: PathBuf,
    /// 原寸の画素（回転オプションで回したあと）。
    pub source: Source,
    pub animated: bool,
}

/// 起動してすぐ（ウィンドウを作るのと並行して）始めた読み込み。最初に表示する画像に使う。
pub struct Preload {
    path: PathBuf,
    animate: bool,
    rotate: RotateOption,
    /// 読み終えた（`thread` を待っても止まらない）。
    ready: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<Result<Prepared, String>>,
}

impl Preload {
    /// 読み終えたら、その画素を `picture` にも送る。
    pub fn start(
        path: PathBuf,
        animate: bool,
        rotate: RotateOption,
        picture: Option<Sender<Picture>>,
    ) -> Option<Self> {
        let p = path.clone();
        let ready = Arc::new(AtomicBool::new(false));
        let done = ready.clone();
        let thread = std::thread::Builder::new()
            .name("preload".into())
            .spawn(move || {
                let result = prepare(&p, None, animate, rotate, |source, animated| {
                    // 仮の表示が出たのに本番の画面がまだと判断しないよう、先に印を付ける。
                    // 残り（縮めた段）はすぐにできるので、使う側が待つ。
                    done.store(true, Ordering::Release);
                    if let Some(tx) = picture {
                        let _ = tx.send(Picture {
                            path: p.clone(),
                            source: source.clone(),
                            animated,
                        });
                    }
                });
                done.store(true, Ordering::Release);
                result
            })
            .ok()?;
        Some(Self {
            path,
            animate,
            rotate,
            ready,
            thread,
        })
    }

    fn is_for(&self, req: &Request) -> bool {
        self.path == req.path
            && req.partner.is_none()
            && self.animate == req.options.animate
            && self.rotate == req.options.rotate
    }

    /// 同じ画像の依頼なら、読み終えるのを待って結果を返す。
    fn take_for(slot: &Mutex<Option<Self>>, req: &Request) -> Option<Result<Prepared, String>> {
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        let preload = slot.take_if(|p| p.is_for(req))?;
        drop(slot);
        preload.thread.join().ok()
    }
}

/// 1枚のフレームのテクスチャ。表示用の段（原寸、1/2、1/4 …）を持つ。
pub struct FrameTextures {
    /// textures[0] が段 `LoadedImage::base_level` にあたる。
    pub textures: Vec<TextureHandle>,
    pub delay: Duration,
}

/// 読み込んだ画像。
pub struct LoadedImage {
    pub path: PathBuf,
    /// 編集した画像の、どの段階のものか（ファイルのままなら 0）。
    pub version: u64,
    /// 漫画モードで、つなげて見開きにした相手（次のファイル）。
    pub partner: Option<PathBuf>,
    /// 相手が読めず、1枚だけになった。
    pub partner_failed: bool,
    /// 表示する向き（回転オプションで回したあと）の大きさ。
    pub width: u32,
    pub height: u32,
    /// 回転オプションで時計回りに回した回数（0〜3）。
    pub quarter_turns: u8,
    /// 元のファイルの形式名。
    pub format: String,
    /// ファイルが途中で切れていて、読めた部分だけを表示している。
    pub truncated: bool,
    /// 表示するフレームのテクスチャ（いつも1枚）。アニメーションでは再生につれて中身を入れ替える。
    pub frames: Vec<FrameTextures>,
    /// 元の画素（拡大縮小エンジンで使う）。アニメーションでは最初のフレーム。
    /// 大きい画像を先読みしたものは、メモリを減らすため画面用の縮小だけを持ち、これは None になる
    /// （表示したあとで `Loader::request_source` で読み直す）。
    pub source: Option<Source>,
    /// アニメーションなら、2枚目以降を再生しながら読むスレッド。
    pub stream: Option<AnimStream>,
    /// 今テクスチャに入っているフレームの番号。
    pub shown_frame: usize,
    /// 表示するときに、`stream` が最初に渡すこのフレームへ替える。
    pub start_at: Option<usize>,
    /// テクスチャを作ったときの条件（アニメーションで中身を入れ替えるときに使う）。
    pub texture_options: TextureOptions,
    /// 大きい画像の原寸はGPUに送らないので base_level > 0（原寸に近い表示は拡大縮小エンジンが作る）。
    pub base_level: usize,
    /// 読み込みのときに済ませた、画面用の拡大縮小の結果。表示するときに取り出す。
    pub prescaled: Option<Scaled>,
    pub file_size: u64,
    /// ファイルの更新日時。
    pub modified: Option<SystemTime>,
    /// 元のファイルの1画素あたりのビット数（0 は不明）。
    pub bits_per_pixel: u16,
    /// 透明な部分がある（最初のフレームで判定）。
    pub has_alpha: bool,
    pub load_time: Duration,
}

impl LoadedImage {
    /// 元の画素を持ち続けると、メモリを多く使うか。SVG は画素で持たないので、いつも残す。
    pub fn has_large_source(&self) -> bool {
        is_large(self.width, self.height) && matches!(&self.source, Some(s) if !s.is_drawing())
    }

    /// 読んだあとで、ファイルが書き換えられたか。見開きの相手のことは見ない。
    pub fn is_outdated(&self, path: &Path) -> bool {
        source::metadata(path).is_ok_and(|m| {
            m.modified != self.modified || (self.partner.is_none() && m.len != self.file_size)
        })
    }

    pub fn is_animated(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.total() != Some(1))
    }

    /// 全体のフレーム数（アニメーションで、1周読み終えるまで分からなければ None）。
    pub fn frame_count(&self) -> Option<usize> {
        match &self.stream {
            Some(s) => s.total(),
            None => Some(1),
        }
    }

    /// 回す前の、元の画像の大きさ。
    pub fn original_size(&self) -> (u32, u32) {
        if self.quarter_turns % 2 == 1 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

/// 読み込みの条件。変わったら先読みした画像は使えない。
#[derive(Debug, Clone, Copy)]
pub struct LoadOptions {
    pub max_texture_side: usize,
    pub texture_options: TextureOptions,
    pub animate: bool,
    pub rotate: RotateOption,
    /// 漫画モードでの、つなげ方。
    pub join: Option<Join>,
}

impl LoadOptions {
    /// 同じ見た目の結果になるか（テクスチャの上限は、途中で分かることがあるので比べない）。
    pub fn same_result(&self, other: &LoadOptions) -> bool {
        self.texture_options == other.texture_options
            && self.animate == other.animate
            && self.rotate == other.rotate
            && self.join == other.join
    }
}

/// 画像の大きさ（回したあと）から、画面用の拡大縮小の条件を決める。
pub type PrescaleFn = Arc<dyn Fn(u32, u32) -> Option<Params> + Send + Sync>;

#[derive(Clone)]
pub struct Request {
    pub path: PathBuf,
    /// 見開きにする、次のファイル。
    pub partner: Option<PathBuf>,
    pub options: LoadOptions,
    /// 画面用の拡大縮小まで済ませる（先読みのとき）。表示を待っている画像では None にして、
    /// 粗い縮小でもすぐに見せ、高画質の縮小はそのあとで作る。
    pub prescale: Option<PrescaleFn>,
    /// 大きい画像でも元の画素を残す。false なら、画面用の縮小ができたら手放す。
    pub keep_source: bool,
    /// アニメーションを、最初でなく途中のフレームから始める。
    pub start_at: Option<StartAt>,
}

/// アニメーションを始めるフレーム。
#[derive(Debug, Clone, Copy)]
pub struct StartAt {
    pub frame: usize,
    /// 最初のフレームがちらっと見えないよう、そのフレームが読めるまで、ここまでは待つ。
    pub wait: Duration,
}

impl Request {
    /// 見開きにする相手と、つなげ方。
    fn spread(&self) -> Option<(&Path, &Join)> {
        self.partner.as_deref().zip(self.options.join.as_ref())
    }
}

pub struct Response {
    pub path: PathBuf,
    /// 頼まれたときの、見開きの相手。
    pub partner: Option<PathBuf>,
    pub prefetch: bool,
    pub options: LoadOptions,
    pub result: Result<LoadedImage, String>,
}

/// 表示中の画像の、元の画素の読み直しの結果。
pub struct SourceResponse {
    pub path: PathBuf,
    pub partner: Option<PathBuf>,
    pub options: LoadOptions,
    pub result: Result<Arc<RgbaImage>, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Task {
    Show,
    Prefetch,
    /// 元の画素だけを読む。
    Source,
}

/// 元の画素だけの読み直しの依頼。
struct SourceRequest {
    path: PathBuf,
    partner: Option<PathBuf>,
    options: LoadOptions,
    /// 拡大などで今すぐ要る。false なら、先読みが済んでから読む。
    urgent: bool,
}

/// 読み込みの依頼。表示する画像は最後のものだけ、先読みは最後に頼まれた組だけを残す。
#[derive(Default)]
struct Queue {
    current: Option<Request>,
    prefetch: VecDeque<Request>,
    source: Option<SourceRequest>,
    /// 今読んでいるか、読み終えて受け取りを待っているファイル。同じものを二重に読まない。
    in_flight: Vec<(PathBuf, Option<PathBuf>, LoadOptions)>,
    /// 先読みと、急がない読み直しに使っているスレッドの数。
    prefetching: usize,
    closed: bool,
}

impl Queue {
    fn is_in_flight(&self, r: &Request) -> bool {
        self.in_flight
            .iter()
            .any(|(p, q, o)| *p == r.path && *q == r.partner && o.same_result(&r.options))
    }

    /// 次に読むもの。先読みは `max_prefetch` 本までにして、表示する画像のためのスレッドを空けておく。
    fn next(&mut self, max_prefetch: usize) -> Option<(Request, Task)> {
        // 先読みで読んでいる最中なら、その結果を表示に使うので読まない。
        let current = self.current.take().filter(|r| !self.is_in_flight(r));
        if let Some(r) = current {
            self.start(&r);
            return Some((r, Task::Show));
        }
        if self.source.as_ref().is_some_and(|s| s.urgent) {
            return self.next_source();
        }
        if self.prefetching >= max_prefetch {
            return None;
        }
        while let Some(r) = self.prefetch.pop_front() {
            if !self.is_in_flight(&r) {
                self.start(&r);
                self.prefetching += 1;
                return Some((r, Task::Prefetch));
            }
        }
        self.next_source()
    }

    fn start(&mut self, r: &Request) {
        self.in_flight
            .push((r.path.clone(), r.partner.clone(), r.options));
    }

    fn next_source(&mut self) -> Option<(Request, Task)> {
        let s = self.source.take()?;
        self.prefetching += 1;
        let req = Request {
            path: s.path,
            partner: s.partner,
            options: s.options,
            prescale: None,
            keep_source: true,
            start_at: None,
        };
        Some((req, Task::Source))
    }

    /// 先読みの依頼を置き換える。もう読んでいるものは、その結果が届くので除く。
    fn set_prefetch(&mut self, reqs: Vec<Request>) {
        self.prefetch = reqs.into_iter().filter(|r| !self.is_in_flight(r)).collect();
    }

    /// 画面の側が結果を受け取った。
    fn received(&mut self, path: &Path, partner: Option<&Path>, options: &LoadOptions) {
        if let Some(i) = self
            .in_flight
            .iter()
            .position(|(p, q, o)| p == path && q.as_deref() == partner && o.same_result(options))
        {
            self.in_flight.swap_remove(i);
        }
    }
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    preload: Mutex<Option<Preload>>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Loader {
    shared: Arc<Shared>,
    rx: Receiver<Response>,
    source_rx: Receiver<SourceResponse>,
}

impl Loader {
    pub fn new(ctx: egui::Context, preload: Option<Preload>) -> Self {
        let shared = Arc::new(Shared {
            preload: Mutex::new(preload),
            ..Shared::default()
        });
        let (res_tx, rx) = channel::<Response>();
        let (source_tx, source_rx) = channel::<SourceResponse>();
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        // 1本は表示する画像のために空けておき、残りで先読みする。先読みする枚数は変わらないので、
        // 増やしても使うメモリはほとんど変わらない。
        let threads = match cores {
            0..=3 => 2,
            4..=7 => 3,
            _ => 4,
        };
        for i in 0..threads {
            let (shared, ctx, res_tx) = (shared.clone(), ctx.clone(), res_tx.clone());
            let source_tx = source_tx.clone();
            std::thread::Builder::new()
                .name(format!("image-loader-{i}"))
                .spawn(move || {
                    loop {
                        let (req, task) = {
                            let mut q = shared.lock();
                            loop {
                                if q.closed {
                                    return;
                                }
                                if let Some(job) = q.next(threads - 1) {
                                    break job;
                                }
                                q = shared.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
                            }
                        };
                        if task == Task::Source {
                            let result = catch_panic(|| load_source(&req));
                            shared.lock().prefetching -= 1;
                            shared.wake.notify_one();
                            let resp = SourceResponse {
                                path: req.path,
                                partner: req.partner,
                                options: req.options,
                                result,
                            };
                            if source_tx.send(resp).is_err() {
                                return;
                            }
                            ctx.request_repaint();
                            continue;
                        }
                        let is_prefetch = task == Task::Prefetch;
                        let result = catch_panic(|| load(&ctx, &req, &shared.preload));
                        shared.lock().prefetching -= usize::from(is_prefetch);
                        shared.wake.notify_one();
                        let resp = Response {
                            path: req.path,
                            partner: req.partner,
                            prefetch: is_prefetch,
                            options: req.options,
                            result,
                        };
                        if res_tx.send(resp).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                })
                .expect("failed to spawn loader thread");
        }
        Self {
            shared,
            rx,
            source_rx,
        }
    }

    fn lock_preload(&self) -> MutexGuard<'_, Option<Preload>> {
        let slot = &self.shared.preload;
        slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 起動してすぐ読み始めた画像を、もう読み終えているか。
    pub fn is_preloaded(&self) -> bool {
        let slot = self.lock_preload();
        slot.as_ref()
            .is_some_and(|p| p.ready.load(Ordering::Acquire))
    }

    /// 起動してすぐ読み始めた画像の依頼で、もう読み終えていれば、その場で仕上げて返す。
    pub fn take_preloaded(
        &self,
        ctx: &egui::Context,
        req: &Request,
    ) -> Option<Result<LoadedImage, String>> {
        let ready = {
            let slot = self.lock_preload();
            slot.as_ref()
                .is_some_and(|p| p.is_for(req) && p.ready.load(Ordering::Acquire))
        };
        ready.then(|| load(ctx, req, &self.shared.preload))
    }

    /// 読み終えた結果を1つ受け取る。
    pub fn try_recv(&self) -> Option<Response> {
        let resp = self.rx.try_recv().ok()?;
        self.shared
            .lock()
            .received(&resp.path, resp.partner.as_deref(), &resp.options);
        Some(resp)
    }

    pub fn request(&self, req: Request) {
        self.shared.lock().current = Some(req);
        self.shared.wake.notify_all();
    }

    /// 元の画素の読み直しの結果を1つ受け取る。
    pub fn try_recv_source(&self) -> Option<SourceResponse> {
        self.source_rx.try_recv().ok()
    }

    /// 画素を手放した画像の、元の画素だけを読み直す。依頼は最後の1つだけを残す。
    pub fn request_source(
        &self,
        path: PathBuf,
        partner: Option<PathBuf>,
        options: LoadOptions,
        urgent: bool,
    ) {
        self.shared.lock().source = Some(SourceRequest {
            path,
            partner,
            options,
            urgent,
        });
        self.shared.wake.notify_all();
    }

    /// まだ始めていない読み直しを急がせる。
    pub fn hurry_source(&self) {
        if let Some(s) = &mut self.shared.lock().source {
            s.urgent = true;
        }
        self.shared.wake.notify_all();
    }

    /// まだ始めていない読み直しをやめる。
    pub fn cancel_source(&self) {
        self.shared.lock().source = None;
    }

    pub fn prefetch(&self, reqs: Vec<Request>) {
        self.shared.lock().set_prefetch(reqs);
        self.shared.wake.notify_all();
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.wake.notify_all();
    }
}

/// 静止画の原寸をGPUに送る上限（画素数）。これより大きい画像は、縮めた段だけを送る。
/// 原寸の転送は画面のスレッドで行われるので、大きいと操作が止まる。
const MAX_UPLOAD_PIXELS: u64 = 4_000_000;

/// 静止画の原寸をGPUに送るか。
pub fn uploads_original(width: u32, height: u32, max_side: u32) -> bool {
    width.max(height) <= max_side && width as u64 * height as u64 <= MAX_UPLOAD_PIXELS
}

/// 元の画素を持ち続けると、メモリを多く使う大きさか。小さい画像は手放しても得が少ないので、
/// すぐに拡大できるよう、いつも残す。
fn is_large(width: u32, height: u32) -> bool {
    width as u64 * height as u64 > MAX_UPLOAD_PIXELS
}

/// 壊れたファイルでデコーダーがパニックしても、読み込みのスレッドは残す。
pub fn catch_panic<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err("decoder panicked".into()))
}

/// 表示する向きとつなげ方の画素を、その場で読む（表示中の画像が、元の画素を持っていないとき）。
pub fn read_shown(
    path: PathBuf,
    partner: Option<PathBuf>,
    options: LoadOptions,
) -> Result<Arc<RgbaImage>, String> {
    catch_panic(|| {
        load_source(&Request {
            path,
            partner,
            options,
            prescale: None,
            keep_source: true,
            start_at: None,
        })
    })
}

/// 元の画素だけを読む。
fn load_source(req: &Request) -> Result<Arc<RgbaImage>, String> {
    let (animate, rotate_option) = (req.options.animate, req.options.rotate);
    if let Some((partner, join)) = req.spread() {
        let (first, second) = decode_both(&req.path, partner);
        let image = join_pages(first?.first.image, second?.first.image, join, rotate_option).0;
        return Ok(Arc::new(image));
    }
    let decoded = decode::decode(&req.path, animate)?;
    let turns = rotate_option.quarter_turns(decoded.width(), decoded.height());
    Ok(Arc::new(rotate(decoded.first.image, turns)))
}

/// 見開きの2枚を、同時に読む。
fn decode_both(
    first: &Path,
    second: &Path,
) -> (
    Result<decode::Decoded, String>,
    Result<decode::Decoded, String>,
) {
    std::thread::scope(|s| {
        let second = s.spawn(|| decode::decode(second, false));
        let first = decode::decode(first, false);
        let second = second.join();
        (
            first,
            second.unwrap_or_else(|_| Err("decoder panicked".into())),
        )
    })
}

/// 2枚をつなげて、回転オプションの処理をする。つなげたあとに回した回数も返す。
fn join_pages(
    first: RgbaImage,
    second: RgbaImage,
    join: &Join,
    option: RotateOption,
) -> (RgbaImage, u8) {
    let turn = |img: RgbaImage| {
        let turns = option.quarter_turns(img.width(), img.height());
        (rotate(img, turns), turns)
    };
    if join.rotate_first {
        (join.join(turn(first).0, turn(second).0), 0)
    } else {
        turn(join.join(first, second))
    }
}

/// 1枚目の画素を読み、表示する向きにする（見本のため）。
pub fn read_upright(path: &Path, option: RotateOption) -> Result<Source, String> {
    catch_panic(|| {
        let decoded = decode::decode(path, false)?;
        let turns = option.quarter_turns(decoded.width(), decoded.height());
        Ok(match decoded.drawing {
            Some(d) => Source::Drawing(Arc::new(d.turned(turns))),
            None => Source::Pixels(Arc::new(rotate(decoded.first.image, turns))),
        })
    })
}

/// デコードして向きを直し、縮めた段を作る。
/// 原寸の画素ができたら、段を作る前に `on_image`（画素、アニメーションか）を呼ぶ。
fn prepare(
    path: &Path,
    spread: Option<(&Path, &Join)>,
    animate: bool,
    rotate_option: RotateOption,
    on_image: impl FnOnce(&Source, bool),
) -> Result<Prepared, String> {
    let start = Instant::now();
    let mut partner = None;
    let mut partner_failed = false;
    let mut truncated = false;
    let decoded = match spread {
        Some((path2, join)) => {
            let (first, second) = decode_both(path, path2);
            partner_failed = second.is_err();
            truncated = second.as_ref().is_ok_and(|d| d.truncated);
            partner = second.ok().map(|second| (second.first.image, join));
            first?
        }
        None => decode::decode(path, animate)?,
    };
    let joined = partner.is_some();
    let (image, turns, opaque) = match partner {
        Some((second, join)) => {
            let (image, turns) = join_pages(decoded.first.image, second, join, rotate_option);
            let opaque = is_opaque(&image);
            (image, turns, opaque)
        }
        None => {
            let turns = rotate_option.quarter_turns(decoded.width(), decoded.height());
            // JPEG には透明な部分が無いので調べない（大きい写真では調べるだけでも時間がかかる）。
            let opaque = decoded.format == "JPEG" || is_opaque(&decoded.first.image);
            (rotate(decoded.first.image, turns), turns, opaque)
        }
    };
    let image = Arc::new(image);
    // 見開きにつなげたものは、画素のまま使う。
    let drawing = decoded.drawing.filter(|_| !joined);
    let source = match drawing {
        Some(d) => Source::Drawing(Arc::new(d.turned(turns))),
        None => Source::Pixels(image.clone()),
    };
    on_image(&source, decoded.animation.is_some());
    let smaller = smaller_levels(&image, opaque);
    Ok(Prepared {
        levels: std::iter::once(image)
            .chain(smaller.into_iter().map(Arc::new))
            .collect(),
        source,
        quarter_turns: turns,
        opaque,
        format: decoded.format,
        truncated: decoded.truncated || truncated,
        delay: decoded.first.delay,
        animation: decoded.animation,
        bits_per_pixel: decoded.bits_per_pixel,
        partner_failed,
        time: start.elapsed(),
    })
}

/// 帯に分けて読むときの、1つの帯の行数。`halve` を8回まで帯ごとに行える。
const BAND_ROWS: u32 = 256;

/// 大きい PNG を先読みするとき：帯に分けて読みながら縮め、原寸の画素を一度も持たない。
/// 結果は `load` と同じ。使えない画像では None（普通に読む）。
fn load_banded(ctx: &egui::Context, req: &Request) -> Option<LoadedImage> {
    let start = Instant::now();
    if req.keep_source || req.partner.is_some() {
        return None;
    }
    let prescale = req.prescale.as_ref()?;
    // PNG でないファイルや小さい画像を丸ごと読まないよう、先頭だけを見る。
    let head = source::head(&req.path, 24).ok()?;
    let side = |at: usize| Some(u32::from_be_bytes(*head.get(at..)?.first_chunk()?));
    if !head.starts_with(b"\x89PNG\r\n\x1a\n") || !is_large(side(16)?, side(20)?) {
        return None;
    }
    let meta = source::metadata(&req.path).ok()?;
    let bytes = source::read(&req.path).ok()?;
    let mut bands = decode::PngBands::open(&bytes)?;
    let (width, height) = (bands.width, bands.height);
    if !is_large(width, height) || req.options.rotate.quarter_turns(width, height) != 0 {
        return None;
    }
    // GPU に送る最初の段。
    let max = req.options.max_texture_side as u32;
    let (mut w, mut h, mut base_level) = (width, height, 0);
    while !uploads_original(w, h, max) {
        (w, h) = (w.div_ceil(2), h.div_ceil(2));
        base_level += 1;
    }
    if w.min(h) == 1 || BAND_ROWS >> base_level == 0 {
        return None; // とても細長いものは、段の作り方が変わる。
    }
    let params = prescale(width, height)?;
    let mut resizer = BandResizer::new((width, height), params)?;
    let mut base = Vec::with_capacity(w as usize * h as usize * 4);
    let mut opaque = true;
    while let Some(band) = bands.next(BAND_ROWS)? {
        let band_opaque = is_opaque(&band);
        opaque &= band_opaque;
        resizer.push(&band);
        let mut level = band;
        for _ in 0..base_level {
            level = halve(&level, band_opaque);
        }
        base.extend_from_slice(level.as_raw());
    }
    let bits_per_pixel = bands.bits_per_pixel;
    drop(bands);
    drop(bytes);
    let scaled = resizer.finish()?;
    let key = ScaleKey {
        path: req.path.clone(),
        version: 0,
        params,
    };
    let prescaled = scaler::upload(ctx, &scaled, key);
    drop(scaled);
    let levels = build_levels(RgbaImage::from_raw(w, h, base)?, opaque);
    let texture_options = req.options.texture_options;
    Some(LoadedImage {
        path: req.path.clone(),
        version: 0,
        partner: None,
        partner_failed: false,
        width,
        height,
        quarter_turns: 0,
        format: "PNG".into(),
        truncated: false,
        frames: vec![FrameTextures {
            textures: upload_levels(ctx, &req.path, texture_options, base_level, &levels),
            delay: Duration::ZERO,
        }],
        source: None,
        stream: None,
        shown_frame: 0,
        start_at: None,
        texture_options,
        base_level,
        prescaled: Some(prescaled),
        file_size: meta.len,
        modified: meta.modified,
        bits_per_pixel,
        has_alpha: !opaque,
        load_time: start.elapsed(),
    })
}

/// 縮めた段をテクスチャにする。`levels` の最初が段 `first` にあたる。
fn upload_levels<L: std::ops::Deref<Target = RgbaImage>>(
    ctx: &egui::Context,
    path: &Path,
    options: TextureOptions,
    first: usize,
    levels: impl IntoIterator<Item = L>,
) -> Vec<TextureHandle> {
    let name = path.to_string_lossy();
    levels
        .into_iter()
        .enumerate()
        .map(|(i, l)| {
            let size = [l.width() as usize, l.height() as usize];
            let color = ColorImage::from_rgba_unmultiplied(size, l.as_raw());
            let name = format!("{name}#{}", first + i);
            ctx.load_texture(name, color, options)
        })
        .collect()
}

fn load(
    ctx: &egui::Context,
    req: &Request,
    preload: &Mutex<Option<Preload>>,
) -> Result<LoadedImage, String> {
    if let Some(img) = load_banded(ctx, req) {
        return Ok(img);
    }
    let meta = source::metadata(&req.path).ok();
    let mut file_size = meta.map_or(0, |m| m.len);
    let modified = meta.and_then(|m| m.modified);
    let prepared = Preload::take_for(preload, req).unwrap_or_else(|| {
        prepare(
            &req.path,
            req.spread(),
            req.options.animate,
            req.options.rotate,
            |_, _| (),
        )
    })?;
    let partner_failed = prepared.partner_failed;
    let partner = req.partner.clone().filter(|_| !partner_failed);
    if let Some(p) = &partner {
        file_size += source::metadata(p).map_or(0, |m| m.len);
    }
    let start = Instant::now();
    let (turns, opaque) = (prepared.quarter_turns, prepared.opaque);
    let levels = prepared.levels;
    let (width, height) = levels[0].dimensions();
    let max = req.options.max_texture_side;
    // アニメーションは拡大縮小エンジンを通さないので、原寸も送る。
    let animated = prepared.animation.is_some();
    let base_level = levels
        .iter()
        .position(|l| {
            let (w, h) = l.dimensions();
            if animated {
                w.max(h) as usize <= max
            } else {
                uploads_original(w, h, max as u32)
            }
        })
        .unwrap_or(levels.len() - 1);
    let textures = upload_levels(
        ctx,
        &req.path,
        req.options.texture_options,
        base_level,
        levels[base_level..].iter().map(|l| &**l),
    );
    drop(levels);
    // 拡大縮小エンジンのために、元の画素も残す。
    let source = prepared.source;
    let prescaled = match &req.prescale {
        Some(prescale) if !animated => prescale(width, height).map(|params| {
            let key = ScaleKey {
                path: req.path.clone(),
                version: 0,
                params,
            };
            scaler::run(ctx, &source, key)
        }),
        _ => None,
    };
    // 画面用の縮小ができていれば、大きい元の画素は手放す。
    let keep =
        req.keep_source || prescaled.is_none() || source.is_drawing() || !is_large(width, height);
    let source = keep.then_some(source);
    // 2枚目以降は、別スレッドで再生しながら読む（最初のフレームと同じ段を作る）。
    let start_at = req.start_at.filter(|s| animated && s.frame > 0);
    let first = start_at.map(|s| s.frame);
    let mut stream = prepared.animation.map(|source| {
        AnimStream::start(source, ctx.clone(), first, move |img| {
            let opaque = is_opaque(&img);
            build_levels(rotate(img, turns), opaque)
                .into_iter()
                .skip(base_level)
                .map(|l| {
                    let size = [l.width() as usize, l.height() as usize];
                    ColorImage::from_rgba_unmultiplied(size, l.as_raw())
                })
                .collect()
        })
    });
    if let (Some(stream), Some(start)) = (&mut stream, start_at) {
        stream.wait_ready(start.wait);
    }
    Ok(LoadedImage {
        path: req.path.clone(),
        version: 0,
        partner,
        partner_failed,
        width,
        height,
        quarter_turns: turns,
        format: prepared.format,
        truncated: prepared.truncated,
        frames: vec![FrameTextures {
            textures,
            delay: prepared.delay,
        }],
        source,
        stream,
        shown_frame: 0,
        start_at: first,
        texture_options: req.options.texture_options,
        base_level,
        prescaled,
        file_size,
        modified,
        bits_per_pixel: prepared.bits_per_pixel,
        has_alpha: !opaque,
        load_time: prepared.time + start.elapsed(),
    })
}

/// 編集した画像を表示するために、元の画像から受け継ぐもの。
#[derive(Clone)]
pub struct Look {
    pub path: PathBuf,
    pub partner: Option<PathBuf>,
    pub format: String,
    pub file_size: u64,
    pub modified: Option<SystemTime>,
    pub bits_per_pixel: u16,
    pub load_time: Duration,
}

impl LoadedImage {
    pub fn look(&self) -> Look {
        Look {
            path: self.path.clone(),
            partner: self.partner.clone(),
            format: self.format.clone(),
            file_size: self.file_size,
            modified: self.modified,
            bits_per_pixel: self.bits_per_pixel,
            load_time: self.load_time,
        }
    }
}

/// 編集した画素（sRGB）を、表示できるようにする。画面用の拡大縮小まで済ませる。
pub fn from_pixels(
    ctx: &egui::Context,
    look: Look,
    version: u64,
    image: Arc<RgbaImage>,
    options: &LoadOptions,
    prescale: &PrescaleFn,
) -> LoadedImage {
    let (width, height) = image.dimensions();
    let opaque = is_opaque(&image);
    let source = Source::Pixels(image.clone());
    let smaller = smaller_levels(&image, opaque);
    let levels: Vec<Arc<RgbaImage>> = std::iter::once(image)
        .chain(smaller.into_iter().map(Arc::new))
        .collect();
    let max = options.max_texture_side as u32;
    let base_level = levels
        .iter()
        .position(|l| uploads_original(l.width(), l.height(), max))
        .unwrap_or(levels.len() - 1);
    let texture_options = options.texture_options;
    let shown = levels[base_level..].iter().map(|l| &**l);
    let textures = upload_levels(ctx, &look.path, texture_options, base_level, shown);
    let prescaled = prescale(width, height).map(|params| {
        let path = look.path.clone();
        let key = ScaleKey {
            path,
            version,
            params,
        };
        scaler::run(ctx, &source, key)
    });
    LoadedImage {
        path: look.path,
        version,
        partner: look.partner,
        partner_failed: false,
        width,
        height,
        quarter_turns: 0,
        format: look.format,
        truncated: false,
        frames: vec![FrameTextures {
            textures,
            delay: Duration::ZERO,
        }],
        source: Some(source),
        stream: None,
        shown_frame: 0,
        start_at: None,
        texture_options,
        base_level,
        prescaled,
        file_size: look.file_size,
        modified: look.modified,
        bits_per_pixel: look.bits_per_pixel,
        has_alpha: !opaque,
        load_time: look.load_time,
    }
}

/// 時計回りに `turns` 回、90° 回す。
pub fn rotate(img: RgbaImage, turns: u8) -> RgbaImage {
    use image::imageops;
    match turns % 4 {
        1 => imageops::rotate90(&img),
        2 => imageops::rotate180(&img),
        3 => imageops::rotate270(&img),
        _ => img,
    }
}

/// 段の最小の大きさ。これより小さい段は作らない。
const MIN_LEVEL_SIDE: u32 = 64;

/// 原寸から 1/2 ずつ縮めた段を作る（GPUのミップマップの代わり。大きく縮小しても荒れにくくする）。
/// 本格的な拡大縮小エンジン（Lanczos3 など）は別に入れる。
pub fn build_levels(base: RgbaImage, opaque: bool) -> Vec<RgbaImage> {
    let smaller = smaller_levels(&base, opaque);
    std::iter::once(base).chain(smaller).collect()
}

/// `build_levels` の、2段目から先。
fn smaller_levels(base: &RgbaImage, opaque: bool) -> Vec<RgbaImage> {
    let mut levels: Vec<RgbaImage> = Vec::new();
    loop {
        let last = levels.last().unwrap_or(base);
        if last.width().max(last.height()) <= MIN_LEVEL_SIDE
            || last.width() == 1
            || last.height() == 1
        {
            break;
        }
        let next = halve(last, opaque);
        levels.push(next);
    }
    levels
}

/// 透明な画素が1つも無いか。まとめて調べると速いので、1万画素ほどずつ見る。
pub fn is_opaque(img: &RgbaImage) -> bool {
    let alpha = u32::from_ne_bytes([0, 0, 0, 255]);
    img.as_raw().chunks(1 << 15).all(|block| {
        let and = block
            .as_chunks::<4>()
            .0
            .iter()
            .fold(u32::MAX, |a, p| a & u32::from_ne_bytes(*p));
        and & alpha == alpha
    })
}

/// `halve` の、透明な画素が無く、幅が偶数のとき用の速い版。結果は同じ。
fn halve_opaque_row(r0: &[u8], r1: &[u8], out: &mut [u8]) {
    let pairs = r0.as_chunks::<8>().0.iter().zip(r1.as_chunks::<8>().0);
    for (o, (a, b)) in out.as_chunks_mut::<4>().0.iter_mut().zip(pairs) {
        for c in 0..4 {
            let s = a[c] as u16 + a[c + 4] as u16 + b[c] as u16 + b[c + 4] as u16;
            o[c] = ((s + 2) / 4) as u8;
        }
    }
}

/// 2×2の平均で半分にする。アルファで重みを付けて、透明部分の色がにじまないようにする。
/// `opaque` は、透明な画素が1つも無いと分かっているときに true にする（速くなる）。
/// （アニメーションでは毎フレーム呼ぶので、行ごとに切り出して速く回す。4つとも不透明なら単純な平均。）
pub fn halve(src: &RgbaImage, opaque: bool) -> RgbaImage {
    let (w, h) = src.dimensions();
    let nw = w.div_ceil(2);
    let nh = h.div_ceil(2);
    let stride = w as usize * 4;
    let raw = src.as_raw();
    let mut out = vec![0u8; nw as usize * nh as usize * 4];
    let fast = w % 2 == 0 && opaque;
    for (y, out_row) in out.chunks_exact_mut(nw as usize * 4).enumerate() {
        let y0 = (2 * y).min(h as usize - 1);
        let y1 = (2 * y + 1).min(h as usize - 1);
        let r0 = &raw[y0 * stride..][..stride];
        let r1 = &raw[y1 * stride..][..stride];
        if fast {
            halve_opaque_row(r0, r1, out_row);
            continue;
        }
        for (x, o) in out_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x0 = (2 * x).min(w as usize - 1) * 4;
            let x1 = (2 * x + 1).min(w as usize - 1) * 4;
            let px = [
                &r0[x0..x0 + 4],
                &r0[x1..x1 + 4],
                &r1[x0..x0 + 4],
                &r1[x1..x1 + 4],
            ];
            if px.iter().all(|p| p[3] == 255) {
                for c in 0..3 {
                    let s: u32 = px.iter().map(|p| p[c] as u32).sum();
                    o[c] = ((s + 2) / 4) as u8;
                }
                o[3] = 255;
                continue;
            }
            let a_sum: u32 = px.iter().map(|p| p[3] as u32).sum();
            for c in 0..3 {
                let s: u32 = px.iter().map(|p| p[c] as u32 * p[3] as u32).sum();
                // 全部が透明なら色は 0 のまま。
                o[c] = (s + a_sum / 2).checked_div(a_sum).unwrap_or(0) as u8;
            }
            o[3] = ((a_sum + 2) / 4) as u8;
        }
    }
    RgbaImage::from_raw(nw, nh, out).expect("size matches")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn request(name: &str) -> Request {
        Request {
            partner: None,
            path: name.into(),
            options: LoadOptions {
                join: None,
                max_texture_side: 8192,
                texture_options: TextureOptions::LINEAR,
                animate: true,
                rotate: RotateOption::None,
            },
            prescale: None,
            keep_source: false,
            start_at: None,
        }
    }

    #[test]
    fn queue_keeps_a_thread_for_the_shown_image() {
        let mut q = Queue {
            prefetch: ["a", "b", "c"].map(request).into(),
            ..Queue::default()
        };
        let (a, task) = q.next(2).unwrap();
        assert!(task == Task::Prefetch && a.path == *"a");
        assert!(q.next(2).is_some());
        assert!(q.next(2).is_none(), "先読みは2本まで");
        q.current = Some(request("x"));
        let (x, task) = q.next(2).unwrap();
        assert!(task == Task::Show && x.path == *"x");
        q.received(&a.path, None, &a.options);
        q.prefetching -= 1;
        assert_eq!(q.next(2).unwrap().0.path, PathBuf::from("c"));
    }

    #[test]
    fn queue_does_not_read_the_same_file_twice() {
        let mut q = Queue {
            prefetch: ["a", "a"].map(request).into(),
            ..Queue::default()
        };
        let (a, _) = q.next(2).unwrap();
        q.current = Some(request("a"));
        assert!(q.next(2).is_none(), "先読み中の結果を使う");
        // 読み終えても、受け取るまでは読み直さない。
        q.prefetching = 0;
        q.set_prefetch(vec![request("a")]);
        assert!(q.next(2).is_none());
        q.received(&a.path, None, &a.options);
        assert!(q.next(2).is_none(), "読んでいる間に頼まれた分は残さない");
        q.prefetch = [request("a")].into();
        assert!(q.next(2).is_some());
        // 条件が違えば読み直す。
        let mut other = request("a");
        other.options.rotate = RotateOption::Half;
        q.current = Some(other);
        assert!(q.next(2).is_some());
    }

    #[test]
    fn queue_reads_the_source_after_prefetch_unless_urgent() {
        let source = |urgent| {
            let r = request("shown");
            Some(SourceRequest {
                partner: None,
                path: r.path,
                options: r.options,
                urgent,
            })
        };
        let mut q = Queue {
            prefetch: ["a", "b"].map(request).into(),
            source: source(false),
            ..Queue::default()
        };
        assert_eq!(q.next(2).unwrap().1, Task::Prefetch);
        assert_eq!(q.next(2).unwrap().1, Task::Prefetch);
        assert!(q.next(2).is_none(), "急がない読み直しは、空いてから");
        q.source.as_mut().unwrap().urgent = true;
        assert_eq!(q.next(2).unwrap().1, Task::Source, "急ぐなら空けた1本で");
        q.prefetching = 0;
        q.source = source(false);
        assert_eq!(q.next(2).unwrap().1, Task::Source);
    }

    #[test]
    fn banded_png_gives_the_same_result() {
        use crate::resample::{Method, Region};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        let noise =
            |x: u32, y: u32, k: u32| (x * 7919 + y * 104_729 + k * 31).wrapping_pow(2) as u8;
        RgbaImage::from_fn(3001, 2701, |x, y| {
            Rgba([noise(x, y, 0), noise(x, y, 1), noise(x, y, 2), 255])
        })
        .save(&path)
        .unwrap();
        let mut req = request("");
        req.path = path;
        req.prescale = Some(Arc::new(|_, _| {
            Some(Params {
                dst_width: 1000,
                dst_height: 900,
                region: Region::full(1000, 900),
                method: Method::Lanczos3,
                linear_light: false,
            })
        }));
        // テクスチャの中身を、名前で比べられるように取り出す。
        let run = |keep_source| {
            let ctx = egui::Context::default();
            let mut req = req.clone();
            req.keep_source = keep_source;
            let img = load(&ctx, &req, &Mutex::new(None)).unwrap();
            assert_eq!(img.source.is_some(), keep_source);
            let manager = ctx.tex_manager();
            let mut taken = manager.write().take_delta();
            let mut deltas = std::mem::take(&mut taken.set);
            taken.clear();
            deltas.retain(|id, _| {
                let shown = img.frames[0]
                    .textures
                    .iter()
                    .chain(img.prescaled.as_ref().map(|s| &s.texture));
                shown.into_iter().any(|t| t.id() == *id)
            });
            let mut images: Vec<_> = deltas
                .into_values()
                .flatten()
                .map(|d| match d.image {
                    egui::ImageData::Color(c) => ([c.width(), c.height()], c.pixels().to_vec()),
                })
                .collect();
            images.sort_by_key(|(size, _)| *size);
            (img, images)
        };
        let ((a, whole), (b, banded)) = (run(true), run(false));
        assert!(load_banded(&egui::Context::default(), &req).is_some());
        assert_eq!((a.width, a.height), (b.width, b.height));
        assert_eq!(a.base_level, b.base_level);
        assert_eq!(a.bits_per_pixel, b.bits_per_pixel);
        assert_eq!((a.format, a.has_alpha), (b.format, b.has_alpha));
        assert!(whole.len() > 2 && whole == banded);
    }

    #[test]
    fn halve_sizes_and_values() {
        let mut img = RgbaImage::new(3, 2);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = Rgba([(x * 100) as u8, (y * 100) as u8, 0, 255]);
        }
        let h = halve(&img, false);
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
        let p = halve(&img, false).get_pixel(0, 0).0;
        assert_eq!(&p[..3], &[255, 0, 0]);
        assert_eq!(p[3], 64);
    }

    #[test]
    fn fast_halve_gives_the_same_result() {
        let mut img = RgbaImage::from_fn(10, 7, |x, y| {
            Rgba([
                (x * 23 + y * 7) as u8,
                (x * y * 5) as u8,
                (y * 31) as u8,
                255,
            ])
        });
        assert!(is_opaque(&img));
        let fast = halve(&img, true);
        let slow = halve(&img, false);
        assert!(fast == slow);
        img.get_pixel_mut(9, 6)[3] = 254;
        assert!(!is_opaque(&img));
    }

    #[test]
    fn levels_stop_at_min_side() {
        let levels = build_levels(RgbaImage::new(1000, 300), false);
        let sizes: Vec<_> = levels.iter().map(|l| l.dimensions()).collect();
        assert_eq!(
            sizes,
            [(1000, 300), (500, 150), (250, 75), (125, 38), (63, 19)]
        );
        assert_eq!(build_levels(RgbaImage::new(10, 10), false).len(), 1);
    }
}
