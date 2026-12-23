//! 縮小した見本（サムネイル）を別のスレッドで作り、メモリに覚える（シート No.201）。

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use egui::{ColorImage, TextureHandle, TextureOptions};
use image::{ImageReader, RgbaImage};

use crate::decode;
use crate::jxl;
use crate::loader;
use crate::resample::{BandResizer, Method, Params, Region};
use crate::scaler::Source;
use crate::view::RotateOption;

/// 見本を作るスレッドの数の上限。
const MAX_WORKERS: usize = 4;
/// これより画素の多い画像は、一度に1枚だけ読む（展開した画素がメモリを大きく使うため）。
const HEAVY_PIXELS: u64 = 16_000_000;
/// 覚えておく見本の合計（バイト）。超えたら、長く見ていないものから捨てる。
const MAX_BYTES: usize = 64 << 20;
/// 帯に分けて読むときの行数。
const BAND_ROWS: u32 = 256;

struct Slot {
    /// 読めなかったら None。
    texture: Option<TextureHandle>,
    /// 最後に描いたときの順番。
    used: u64,
}

impl Slot {
    fn bytes(&self) -> usize {
        self.texture.as_ref().map_or(0, |t| t.byte_size())
    }
}

struct Made {
    path: PathBuf,
    texture: Option<TextureHandle>,
    /// 頼んだときの世代。大きさなどが変わった後に届いたものは使わない。
    generation: u64,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<PathBuf>,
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
    /// 大きい画像を読んでいる間に持つ。
    heavy: Mutex<()>,
}

pub struct Thumbs {
    shared: Arc<Shared>,
    rx: Receiver<Made>,
    slots: HashMap<PathBuf, Slot>,
    clock: u64,
    side: u32,
    rotate: RotateOption,
    generation: u64,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Self {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = channel();
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        for _ in 0..(cores / 2).clamp(1, MAX_WORKERS) {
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
        }
    }

    /// 描く前に毎回呼ぶ。大きさや向きが変わったら、作り直す。
    pub fn begin(&mut self, side: u32, rotate: RotateOption) {
        if (side, rotate) != (self.side, self.rotate) {
            (self.side, self.rotate) = (side, rotate);
            self.slots.clear();
            self.generation += 1;
        }
        self.clock += 1;
        while let Ok(made) = self.rx.try_recv() {
            if made.generation == self.generation {
                let slot = Slot {
                    texture: made.texture,
                    used: self.clock,
                };
                self.slots.insert(made.path, slot);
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
            .filter(|p| !self.slots.contains_key(*p) && !(same && queue.running.contains(*p)))
            .map(Path::to_path_buf)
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
        let path = loop {
            if queue.closed {
                return;
            }
            if !queue.paused
                && let Some(path) = queue.jobs.pop_front()
            {
                break path;
            }
            queue = shared
                .changed
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        };
        queue.running.insert(path.clone());
        let (side, rotate, generation) = (queue.side, queue.rotate, queue.generation);
        drop(queue);

        let heavy = is_heavy(&path).then(|| lock(&shared.heavy));
        let image = make(&path, [side; 2], rotate);
        drop(heavy);
        let texture = image.map(|image| upload(ctx, "thumbnail", &image));
        lock(&shared.queue).running.remove(&path);
        let made = Made {
            path,
            texture,
            generation,
        };
        if tx.send(made).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn is_heavy(path: &Path) -> bool {
    ImageReader::open(path)
        .and_then(ImageReader::with_guessed_format)
        .ok()
        .and_then(|r| match r.format() {
            Some(_) => r.into_dimensions().ok(),
            None => jxl::probe(path).map(|p| (p.width, p.height)),
        })
        .is_some_and(|(w, h)| u64::from(w) * u64::from(h) > HEAVY_PIXELS)
}

pub fn upload(ctx: &egui::Context, name: &str, image: &RgbaImage) -> TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    ctx.load_texture(name, color, TextureOptions::LINEAR)
}

/// `max`（幅と高さ）に収まる見本を作る。小さい画像は、そのままの大きさ。読めなければ None。
pub fn make(path: &Path, max: [u32; 2], rotate: RotateOption) -> Option<RgbaImage> {
    if let Some(image) = make_banded(path, max, rotate) {
        return Some(image);
    }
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

/// PNG を、全体を展開せずに縮める。使えない画像では None（普通に読む）。
fn make_banded(path: &Path, max: [u32; 2], rotate: RotateOption) -> Option<RgbaImage> {
    let is_png = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if !is_png {
        return None;
    }
    std::panic::catch_unwind(|| {
        let bytes = std::fs::read(path).ok()?;
        let mut bands = decode::PngBands::open(&bytes)?;
        let size = (bands.width, bands.height);
        if rotate.quarter_turns(size.0, size.1) != 0 {
            return None;
        }
        let mut resizer = BandResizer::new(size, params(size, max)?)?;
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
