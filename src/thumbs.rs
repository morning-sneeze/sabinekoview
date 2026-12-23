//! 縮小した見本（サムネイル）を別のスレッドで作り、メモリに覚える（シート No.201）。

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::SystemTime;

use egui::{ColorImage, TextureHandle, TextureOptions};
use image::RgbaImage;

use crate::decode;
use crate::loader;
use crate::resample::{BandResizer, Method, Params, Region, resize};
use crate::scaler::Source;
use crate::source;
use crate::view::RotateOption;

/// 見本を作るスレッドの数の上限。
const MAX_WORKERS: usize = 8;
/// 見本を作るために一度に使うメモリの目安（バイト）。大きい画像を、同時にたくさん展開しないため。
const WORK_BYTES: u64 = 256 << 20;
/// 全体を展開するときに使うメモリの見積もり（1画素あたりのバイト数）。
const FULL_BYTES_PER_PIXEL: u64 = 5;
/// 覚えておく見本の合計（バイト）。超えたら、長く見ていないものから捨てる。
const MAX_BYTES: usize = 64 << 20;
/// どこにも出していない間も残しておく見本の合計（バイト）。
const HIDDEN_BYTES: usize = 32 << 20;
/// 帯に分けて読むときの行数。
const BAND_ROWS: u32 = 256;

/// 作ったときのファイルの更新日時と大きさ。変わっていたら作り直す。
type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let meta = source::metadata(path).ok()?;
    Some((meta.modified?, meta.len))
}

struct Slot {
    /// 読めなかったら None。
    texture: Option<TextureHandle>,
    /// 最後に描いたときの順番。
    used: u64,
    stamp: Stamp,
    /// 中身が変わっていないと確かめた回（`Thumbs::session`）。
    checked: u64,
}

impl Slot {
    fn bytes(&self) -> usize {
        self.texture.as_ref().map_or(0, |t| t.byte_size())
    }
}

struct Job {
    path: PathBuf,
    /// もう作ってあれば、そのときの日時と大きさ。同じなら作り直さない。
    made: Option<Stamp>,
}

struct Made {
    path: PathBuf,
    /// 作り直さなくてよければ None。
    texture: Option<Option<TextureHandle>>,
    stamp: Stamp,
    /// 頼んだときの世代。大きさなどが変わった後に届いたものは使わない。
    generation: u64,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    /// 今作っているもの。
    running: HashSet<PathBuf>,
    /// 見本の一辺の上限（物理ピクセル）と向き。
    side: u32,
    rotate: RotateOption,
    generation: u64,
    /// 表示する画像を読んでいる間は、新しいものを始めない。
    paused: bool,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

/// 見本を作るために使っているメモリの見積もり。
static WORK: Budget = Budget {
    used: Mutex::new(0),
    freed: Condvar::new(),
};

struct Budget {
    used: Mutex<u64>,
    freed: Condvar,
}

struct Permit(u64);

impl Budget {
    /// `bytes` を使ってよくなるまで待つ。目安を超える大きさのものは、ほかが無いときに1つだけ通す。
    fn take(&self, bytes: u64) -> Permit {
        let mut used = lock(&self.used);
        while *used > 0 && *used + bytes > WORK_BYTES {
            used = self
                .freed
                .wait(used)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *used += bytes;
        Permit(bytes)
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        *lock(&WORK.used) -= self.0;
        WORK.freed.notify_all();
    }
}

pub struct Thumbs {
    shared: Arc<Shared>,
    rx: Receiver<Made>,
    slots: HashMap<PathBuf, Slot>,
    clock: u64,
    side: u32,
    rotate: RotateOption,
    generation: u64,
    /// 何回目に出したか。隠している間にファイルが変わったかを、出し直すたびに1度だけ確かめる。
    session: u64,
    hidden: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Self {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = channel();
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        for _ in 0..(cores * 3 / 4).clamp(1, MAX_WORKERS) {
            let (shared, tx, ctx) = (shared.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || work(&shared, &tx, &ctx));
        }
        Self {
            shared,
            rx,
            slots: HashMap::new(),
            clock: 0,
            side: 0,
            rotate: RotateOption::None,
            generation: 0,
            session: 0,
            hidden: false,
        }
    }

    /// 出さなくなったとき。残りを作るのをやめ、作った見本は残しておく（すぐ出し直せるように）。
    pub fn hide(&mut self) {
        if self.hidden {
            return;
        }
        self.hidden = true;
        lock(&self.shared.queue).jobs.clear();
        self.clock += 2;
        self.evict(HIDDEN_BYTES);
    }

    /// 描く前に毎回呼ぶ。大きさや向きが変わったら、作り直す。
    pub fn begin(&mut self, side: u32, rotate: RotateOption) {
        if (side, rotate) != (self.side, self.rotate) {
            (self.side, self.rotate) = (side, rotate);
            self.slots.clear();
            self.generation += 1;
        }
        if std::mem::take(&mut self.hidden) {
            self.session += 1;
        }
        self.clock += 1;
        while let Ok(made) = self.rx.try_recv() {
            if made.generation != self.generation {
                continue;
            }
            match made.texture {
                Some(texture) => {
                    let slot = Slot {
                        texture,
                        used: self.clock,
                        stamp: made.stamp,
                        checked: self.session,
                    };
                    self.slots.insert(made.path, slot);
                }
                None => {
                    if let Some(slot) = self.slots.get_mut(&made.path) {
                        slot.checked = self.session;
                    }
                }
            }
        }
        self.evict(MAX_BYTES);
    }

    /// 見本。まだ無ければ None、読めなかったものは `Some(None)`。
    pub fn get(&mut self, path: &Path) -> Option<Option<&TextureHandle>> {
        let slot = self.slots.get_mut(path)?;
        slot.used = self.clock;
        Some(slot.texture.as_ref())
    }

    /// 要るものを、先に作る順に頼む。前に頼んで、まだ始めていないものは取り消す。
    pub fn want<'a>(&self, paths: impl Iterator<Item = &'a Path>, paused: bool) {
        let mut queue = lock(&self.shared.queue);
        let same = queue.generation == self.generation;
        let jobs = paths
            .filter(|p| !(same && queue.running.contains(*p)))
            .filter_map(|p| {
                let slot = self.slots.get(p);
                let needed = slot.is_none_or(|s| s.checked != self.session);
                needed.then(|| Job {
                    path: p.to_path_buf(),
                    made: slot.map(|s| s.stamp),
                })
            })
            .collect();
        queue.jobs = jobs;
        queue.side = self.side;
        queue.rotate = self.rotate;
        queue.generation = self.generation;
        queue.paused = paused;
        drop(queue);
        self.shared.changed.notify_all();
    }

    /// 中身が変わったファイルを作り直す。
    pub fn forget(&mut self, path: &Path) {
        self.slots.remove(path);
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.generation += 1;
    }

    /// 合計が `max` を超えていれば、長く見ていないものから捨てる。今見えているものは残す。
    fn evict(&mut self, max: usize) {
        let mut total: usize = self.slots.values().map(Slot::bytes).sum();
        if total <= max {
            return;
        }
        let mut old: Vec<_> = self
            .slots
            .iter()
            .filter(|(_, s)| s.used + 1 < self.clock)
            .map(|(p, s)| (s.used, s.bytes(), p.clone()))
            .collect();
        old.sort_unstable();
        // 1枚ごとに捨て直さないよう、少し余裕を作る。
        for (_, bytes, path) in old {
            if total <= max / 4 * 3 {
                break;
            }
            total -= bytes;
            self.slots.remove(&path);
        }
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        lock(&self.shared.queue).closed = true;
        self.shared.changed.notify_all();
    }
}

fn work(shared: &Shared, tx: &Sender<Made>, ctx: &egui::Context) {
    loop {
        let mut queue = lock(&shared.queue);
        let Job { path, made } = loop {
            if queue.closed {
                return;
            }
            if !queue.paused
                && let Some(job) = queue.jobs.pop_front()
            {
                break job;
            }
            queue = shared
                .changed
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        };
        queue.running.insert(path.clone());
        let (side, rotate, generation) = (queue.side, queue.rotate, queue.generation);
        drop(queue);

        let stamp = stamp(&path);
        let texture = (made != Some(stamp)).then(|| {
            let image = make(&path, [side; 2], rotate);
            image.map(|image| upload(ctx, "thumbnail", &image))
        });
        lock(&shared.queue).running.remove(&path);
        let made = Made {
            path,
            texture,
            stamp,
            generation,
        };
        if tx.send(made).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

pub fn upload(ctx: &egui::Context, name: &str, image: &RgbaImage) -> TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    ctx.load_texture(name, color, TextureOptions::LINEAR)
}

/// `max`（幅と高さ）に収まる見本を作る。小さい画像は、そのままの大きさ。読めなければ None。
pub fn make(path: &Path, max: [u32; 2], rotate: RotateOption) -> Option<RgbaImage> {
    let light = make_reduced(path, max, rotate).or_else(|| make_banded(path, max, rotate));
    if light.is_some() {
        return light;
    }
    let pixels = decode::probe(path).map_or(0, |p| u64::from(p.width) * u64::from(p.height));
    let _permit = WORK.take(pixels * FULL_BYTES_PER_PIXEL);
    let source = loader::read_upright(path, rotate).ok()?;
    match (params(source.dimensions(), max), source) {
        (Some(params), source) => Some(source.scale(&params)),
        (None, Source::Pixels(image)) => Some(Arc::unwrap_or_clone(image)),
        (None, Source::Drawing(drawing)) => drawing.draw().ok(),
    }
}

/// 縮める大きさ。縮めなくてよければ None。
fn params((w, h): (u32, u32), max: [u32; 2]) -> Option<Params> {
    let scale = (max[0] as f64 / w as f64).min(max[1] as f64 / h as f64);
    if scale >= 1.0 {
        return None;
    }
    let size = |v: u32| ((v as f64 * scale).round() as u32).max(1);
    let (dst_width, dst_height) = (size(w), size(h));
    Some(Params {
        dst_width,
        dst_height,
        region: Region::full(dst_width, dst_height),
        method: Method::Lanczos3,
        linear_light: false,
    })
}

/// JPEG を、縮めながら展開する。使えない画像では None（普通に読む）。
fn make_reduced(path: &Path, max: [u32; 2], rotate: RotateOption) -> Option<RgbaImage> {
    let is_jpeg = path.extension().is_some_and(|e| {
        let is = |x: &str| e.eq_ignore_ascii_case(x);
        ["jpg", "jpeg", "jpe", "jfif"].into_iter().any(is)
    });
    if !is_jpeg {
        return None;
    }
    std::panic::catch_unwind(|| {
        let bytes = source::read(path).ok()?;
        let jpeg = decode::ReducedJpeg::open(&bytes)?;
        let turns = rotate.quarter_turns(jpeg.width, jpeg.height);
        let size = match turns % 2 {
            0 => (jpeg.width, jpeg.height),
            _ => (jpeg.height, jpeg.width),
        };
        let params = params(size, max)?;
        // 仕上げの縮小で細部がきれいに残るよう、2倍以上の大きさで展開する。
        let long = params.dst_width.max(params.dst_height) * 2;
        let _permit = WORK.take(bytes.len() as u64 + jpeg.work_bytes());
        let image = loader::rotate(jpeg.decode(long)?, turns);
        Some(resize(&image, &params))
    })
    .ok()
    .flatten()
}

/// PNG を、全体を展開せずに縮める。使えない画像では None（普通に読む）。
fn make_banded(path: &Path, max: [u32; 2], rotate: RotateOption) -> Option<RgbaImage> {
    let is_png = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if !is_png {
        return None;
    }
    std::panic::catch_unwind(|| {
        let bytes = source::read(path).ok()?;
        let mut bands = decode::PngBands::open(&bytes)?;
        let size = (bands.width, bands.height);
        if rotate.quarter_turns(size.0, size.1) != 0 {
            return None;
        }
        let mut resizer = BandResizer::new(size, params(size, max)?)?;
        let band = u64::from(bands.width) * u64::from(BAND_ROWS) * 8;
        let _permit = WORK.take(bytes.len() as u64 + band);
        while let Some(band) = bands.next(BAND_ROWS)? {
            resizer.push(&band);
        }
        resizer.finish()
    })
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn save(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
        let path = dir.join(name);
        RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([x as u8, y as u8, (x * y) as u8, 255])
        })
        .save(&path)
        .unwrap();
        path
    }

    #[test]
    fn thumbnails_fit_the_frame() {
        let dir = tempfile::tempdir().unwrap();
        let path = save(dir.path(), "a.png", 400, 100);
        let size = |max, rotate| make(&path, max, rotate).unwrap().dimensions();
        assert_eq!(size([200, 200], RotateOption::None), (200, 50));
        assert_eq!(size([200, 200], RotateOption::Right), (50, 200));
        assert_eq!(size([999, 999], RotateOption::None), (400, 100));
        assert!(make(&dir.path().join("none.png"), [9, 9], RotateOption::None).is_none());
    }

    #[test]
    fn reading_in_bands_gives_the_same_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let path = save(dir.path(), "a.png", 300, 700);
        let banded = make_banded(&path, [90, 90], RotateOption::None).unwrap();
        let copy = dir.path().join("a.dat"); // 拡張子が違えば、普通に読む。
        std::fs::copy(&path, &copy).unwrap();
        assert_eq!(banded, make(&copy, [90, 90], RotateOption::None).unwrap());
    }

    /// `paths` がそろうまで描き続ける。
    fn wait(thumbs: &mut Thumbs, paths: &[PathBuf], side: u32) {
        let start = Instant::now();
        loop {
            thumbs.begin(side, RotateOption::None);
            if paths.iter().all(|p| thumbs.get(p).is_some()) {
                return;
            }
            thumbs.want(paths.iter().map(PathBuf::as_path), false);
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn made_in_the_background_and_remade_when_the_size_changes() {
        let dir = tempfile::tempdir().unwrap();
        let broken = dir.path().join("broken.png");
        std::fs::write(&broken, "x").unwrap();
        let paths = [save(dir.path(), "a.png", 64, 32), broken];
        let mut thumbs = Thumbs::new(&egui::Context::default());
        wait(&mut thumbs, &paths, 16);
        assert_eq!(
            thumbs.get(&paths[0]).unwrap().unwrap().resolution(),
            [16, 8]
        );
        assert!(thumbs.get(&paths[1]).unwrap().is_none());
        wait(&mut thumbs, &paths, 32);
        assert_eq!(
            thumbs.get(&paths[0]).unwrap().unwrap().resolution(),
            [32, 16]
        );
        thumbs.forget(&paths[0]);
        assert!(thumbs.get(&paths[0]).is_none());
    }

    #[test]
    fn kept_while_hidden_and_remade_only_when_the_file_changed() {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["a.png", "b.png"].map(|n| save(dir.path(), n, 64, 32));
        let mut thumbs = Thumbs::new(&egui::Context::default());
        wait(&mut thumbs, &paths, 16);
        let id = |t: &mut Thumbs, i: usize| t.get(&paths[i]).unwrap().unwrap().id();
        let before = [id(&mut thumbs, 0), id(&mut thumbs, 1)];
        thumbs.hide();
        save(dir.path(), "b.png", 32, 64);
        let start = Instant::now();
        loop {
            thumbs.begin(16, RotateOption::None);
            // 確かめている間も、前の見本を出しておける。
            assert_eq!(id(&mut thumbs, 0), before[0]);
            if paths
                .iter()
                .all(|p| thumbs.slots[p].checked == thumbs.session)
            {
                break;
            }
            thumbs.want(paths.iter().map(PathBuf::as_path), false);
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_ne!(id(&mut thumbs, 1), before[1]);
        assert_eq!(
            thumbs.get(&paths[1]).unwrap().unwrap().resolution(),
            [8, 16]
        );
    }

    /// 縮めながら展開しても、普通に読んだときとほとんど同じになる。
    #[test]
    fn a_reduced_jpeg_looks_like_the_full_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jpg");
        image::RgbImage::from_fn(1203, 805, |x, y| {
            let wave = |v: u32, p: f32| ((v as f32 / p).sin() * 100.0 + 128.0) as u8;
            image::Rgb([wave(x, 60.0), wave(y, 45.0), wave(x + y, 80.0)])
        })
        .save(&path)
        .unwrap();
        let copy = dir.path().join("a.dat"); // 拡張子が違えば、普通に読む。
        std::fs::copy(&path, &copy).unwrap();
        for rotate in [RotateOption::None, RotateOption::Right] {
            let fast = make_reduced(&path, [100, 100], rotate).unwrap();
            let full = make(&copy, [100, 100], rotate).unwrap();
            assert_eq!(fast.dimensions(), full.dimensions());
            let differs = |(a, b): (&u8, &u8)| a.abs_diff(*b) > 6;
            let bad = fast.iter().zip(full.iter()).filter(|p| differs(*p)).count();
            assert!(bad * 100 < fast.len(), "{bad}");
        }
        // 縮めない大きさなら使わない。
        assert!(make_reduced(&path, [2000, 2000], RotateOption::None).is_none());
    }

    #[test]
    fn old_thumbnails_are_dropped_first() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [1, 2, 3].map(|i| save(dir.path(), &format!("{i}.png"), 10, 10));
        let mut thumbs = Thumbs::new(&egui::Context::default());
        wait(&mut thumbs, &paths, 10);
        thumbs.clock += 5;
        thumbs.get(&paths[1]);
        thumbs.evict(500); // 1枚は 400 バイト。
        assert!(thumbs.get(&paths[1]).is_some());
        assert_eq!(thumbs.slots.len(), 1);
    }
}
