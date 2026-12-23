//! 漫画モード：今の画像と次の画像をつなげて、見開きの1枚にする（シート No.96、97、137、138、155）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::Color32;
use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::decode;
use crate::file_list::FileList;
use crate::resample::{self, Method, Params, Region};
use crate::view::RotateOption;

/// つなげた画像の、1辺の長さと画素数の上限。これより大きくなるときは、つなげない。
const MAX_SIDE: u32 = 65535;
const MAX_PIXELS: u64 = 200_000_000;

/// 左右の高さが違うときの合わせ方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Heights {
    /// 大きさは変えず、足りない所を塗りつぶす。
    Fill,
    /// 小さいほうに合わせて縮める。
    Smaller,
    /// 大きいほうに合わせて拡大する。
    Larger,
}

impl Heights {
    pub const ALL: [(Heights, &'static str); 3] = [
        (Heights::Fill, "manga-heights-fill"),
        (Heights::Smaller, "manga-heights-smaller"),
        (Heights::Larger, "manga-heights-larger"),
    ];
}

/// 漫画モードの設定。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MangaSettings {
    pub on: bool,
    /// 右から左に読む（外すと左から右）。
    pub right_to_left: bool,
    /// 横長の画像は、つなげずに1枚で出す。
    pub single_landscape: bool,
    /// 一覧の最初の画像（表紙）は、つなげずに1枚で出す。
    pub single_first: bool,
    /// つなげる前に、1枚ずつ回転オプションの処理をする（外すと、つなげたあと）。
    pub rotate_first: bool,
    pub heights: Heights,
    pub fill_color: Option<[u8; 3]>,
    pub shrink: Method,
    pub enlarge: Method,
    /// 右から左のとき、ツールバーの前・次 / ジャンプのつまみの向きを逆にする。
    pub reverse_toolbar: bool,
    pub reverse_jump: bool,
}

impl Default for MangaSettings {
    fn default() -> Self {
        Self {
            on: false,
            right_to_left: true,
            single_landscape: true,
            single_first: true,
            rotate_first: true,
            heights: Heights::Fill,
            fill_color: None,
            shrink: Method::Lanczos3,
            enlarge: Method::Lanczos3,
            reverse_toolbar: true,
            reverse_jump: true,
        }
    }
}

impl MangaSettings {
    /// 漫画モードで、右から左に読んでいる。
    pub fn is_reversed(&self) -> bool {
        self.on && self.right_to_left
    }

    /// 前の版の設定では、画像のまわりと同じ色も、その色の値で入っている。
    pub fn drop_old_fill_color(&mut self) {
        self.fill_color = self.fill_color.filter(|c| *c != [24; 3]);
    }

    /// つなげ方。漫画モードでなければ None。`canvas` は、画像のまわりの色。
    pub fn join(&self, rotate: RotateOption, canvas: Color32) -> Option<Join> {
        self.on.then_some(Join {
            right_to_left: self.right_to_left,
            single_landscape: self.single_landscape,
            single_first: self.single_first,
            rotate_first: self.rotate_first,
            rotate,
            heights: self.heights,
            fill_color: self
                .fill_color
                .unwrap_or([canvas.r(), canvas.g(), canvas.b()]),
            shrink: self.shrink,
            enlarge: self.enlarge,
        })
    }
}

/// 2枚をつなげるときの条件。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Join {
    right_to_left: bool,
    single_landscape: bool,
    single_first: bool,
    pub rotate_first: bool,
    rotate: RotateOption,
    heights: Heights,
    fill_color: [u8; 3],
    shrink: Method,
    enlarge: Method,
}

/// ヘッダーから分かる、画像の大きさ（Exif の向きを直したあと）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageInfo {
    pub width: u32,
    pub height: u32,
    pub animated: bool,
}

impl Join {
    /// つなげる前の、1枚の大きさ。
    fn page_size(&self, page: PageInfo) -> (u32, u32) {
        let (w, h) = (page.width, page.height);
        if self.rotate_first && self.rotate.quarter_turns(w, h) % 2 == 1 {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// この2枚を見開きにするか。
    fn joins(&self, a: PageInfo, b: PageInfo) -> bool {
        if a.animated || b.animated {
            return false;
        }
        let (a, b) = (self.page_size(a), self.page_size(b));
        if self.single_landscape && (a.0 > a.1 || b.0 > b.1) {
            return false;
        }
        let (a, b) = self.sizes(a, b);
        let (w, h) = (a.0 as u64 + b.0 as u64, a.1.max(b.1) as u64);
        w.max(h) <= MAX_SIDE as u64 && w * h <= MAX_PIXELS
    }

    /// 高さを合わせたあとの、それぞれの大きさ。
    fn sizes(&self, a: (u32, u32), b: (u32, u32)) -> ((u32, u32), (u32, u32)) {
        let height = match self.heights {
            Heights::Fill => return (a, b),
            Heights::Smaller => a.1.min(b.1),
            Heights::Larger => a.1.max(b.1),
        };
        let fit = |(w, h): (u32, u32)| {
            let width = w as f64 * height as f64 / h.max(1) as f64;
            ((width.round() as u32).max(1), height)
        };
        (fit(a), fit(b))
    }

    /// 先に読むほう（`first`）と次の画像を、1枚につなげる。
    pub fn join(&self, first: RgbaImage, second: RgbaImage) -> RgbaImage {
        let (size1, size2) = self.sizes(first.dimensions(), second.dimensions());
        let first = self.resize(first, size1);
        let second = self.resize(second, size2);
        let (left, right) = if self.right_to_left {
            (second, first)
        } else {
            (first, second)
        };
        let [r, g, b] = self.fill_color;
        let height = left.height().max(right.height());
        let (lw, rw) = (left.width() as usize * 4, right.width() as usize * 4);
        let mut out = vec![0; (lw + rw) * height as usize];
        for (y, row) in out.chunks_exact_mut(lw + rw).enumerate() {
            let (l, r_row) = row.split_at_mut(lw);
            for (page, part) in [(&left, l), (&right, r_row)] {
                // 高さが足りないものは、縦の中央に置く。
                let top = (height - page.height()) as usize / 2;
                let source = y.checked_sub(top).filter(|y| *y < page.height() as usize);
                match source {
                    Some(y) => part.copy_from_slice(&page.as_raw()[y * part.len()..][..part.len()]),
                    None => part
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .for_each(|p| *p = [r, g, b, 255]),
                }
            }
        }
        RgbaImage::from_raw(left.width() + right.width(), height, out).expect("size matches")
    }

    fn resize(&self, image: RgbaImage, (width, height): (u32, u32)) -> RgbaImage {
        if image.dimensions() == (width, height) {
            return image;
        }
        let params = Params {
            dst_width: width,
            dst_height: height,
            region: Region::full(width, height),
            method: if height < image.height() {
                self.shrink
            } else {
                self.enlarge
            },
            linear_light: false,
        };
        resample::resize(&image, &params)
    }
}

type Info = Option<PageInfo>;
type Worker = (Sender<PathBuf>, Receiver<(PathBuf, Info)>);

/// 画像の大きさの覚え。見開きにするかを、画像を読む前に決めるのに使う。
#[derive(Default)]
pub struct Pages {
    /// 読めなかったものは None。
    known: HashMap<PathBuf, Info>,
    /// 裏で調べるスレッド（初めて頼むときに作る）。
    worker: Option<Worker>,
    asked: Vec<PathBuf>,
}

impl Pages {
    /// 大きさを返す。まだ知らなければ、その場で調べる。
    fn get(&mut self, path: &Path) -> Info {
        if let Some(info) = self.known.get(path) {
            return *info;
        }
        let info = decode::probe(path);
        self.known.insert(path.to_path_buf(), info);
        info
    }

    /// つなげられないものとして覚える（大きさは分かったのに、読めなかった）。
    pub fn set_broken(&mut self, path: &Path) {
        self.known.insert(path.to_path_buf(), None);
    }

    /// 中身が変わったファイルを忘れる。
    pub fn forget(&mut self, path: &Path) {
        self.known.remove(path);
    }

    /// 裏で調べた結果を受け取る。1つでもあれば true。
    pub fn poll(&mut self) -> bool {
        let Some((_, rx)) = &self.worker else {
            return false;
        };
        let mut any = false;
        while let Ok((path, info)) = rx.try_recv() {
            self.asked.retain(|p| *p != path);
            // 待つ間にその場で調べたものや、読めないと分かったものは、そのままにする。
            self.known.entry(path).or_insert(info);
            any = true;
        }
        any
    }

    fn ask(&mut self, ctx: &egui::Context, path: &Path) {
        if self.asked.iter().any(|p| p == path) {
            return;
        }
        let (tx, _) = self.worker.get_or_insert_with(|| {
            let (tx, jobs) = channel::<PathBuf>();
            let (results, rx) = channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                while let Ok(path) = jobs.recv() {
                    let info = std::panic::catch_unwind(|| decode::probe(&path)).unwrap_or(None);
                    if results.send((path, info)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
            (tx, rx)
        });
        if tx.send(path.to_path_buf()).is_ok() {
            self.asked.push(path.to_path_buf());
        }
    }

    /// `i` 番目と次のファイルを、見開きにするか。
    pub fn is_spread(&mut self, list: &FileList, i: usize, join: &Join) -> bool {
        if i == 0 && join.single_first {
            return false;
        }
        let (Some(a), Some(b)) = (list.path_at(i), list.path_at(i + 1)) else {
            return false;
        };
        match (self.get(a), self.get(b)) {
            (Some(a), Some(b)) => join.joins(a, b),
            _ => false,
        }
    }

    /// 次に出す位置。最後まで出していれば None。
    pub fn next(&mut self, list: &FileList, i: usize, join: &Join) -> Option<usize> {
        let next = i + 1 + usize::from(self.is_spread(list, i, join));
        (next < list.len()).then_some(next)
    }

    /// 前に出す位置。
    pub fn prev(&mut self, list: &FileList, i: usize, join: &Join) -> Option<usize> {
        match i {
            0 => None,
            1 => Some(0),
            _ if self.is_spread(list, i - 2, join) => Some(i - 2),
            _ => Some(i - 1),
        }
    }

    /// 最後のファイルを出すときの位置。先頭から2枚ずつめくったときに、最後が見開きになるなら、その左右の先のほう。
    pub fn last(&mut self, list: &FileList, join: &Join) -> usize {
        let n = list.len();
        let in_pairs = n - n.min(usize::from(join.single_first));
        if in_pairs >= 2 && in_pairs.is_multiple_of(2) && self.is_spread(list, n - 2, join) {
            n - 2
        } else {
            n.saturating_sub(1)
        }
    }

    /// 前後に出す位置を、進む向きを先にして、`range` 組ずつ返す。まだ大きさの分からないファイルに
    /// 当たったら、裏で調べるのを頼んで、そこまでを返す（2つ目の値は、すべて分かっていたか）。
    pub fn neighbors(
        &mut self,
        ctx: &egui::Context,
        list: &FileList,
        i: usize,
        join: &Join,
        range: usize,
        direction: isize,
    ) -> (Vec<usize>, bool) {
        let first = i.saturating_sub(range * 2 + 1);
        let last = (i + range * 2 + 3).min(list.len());
        let mut complete = true;
        for path in (first..last).filter_map(|j| list.path_at(j)) {
            if !self.known.contains_key(path) {
                complete = false;
                self.ask(ctx, path);
            }
        }
        let is_known = |pages: &Self, j: usize| {
            (j..j + 2)
                .filter_map(|j| list.path_at(j))
                .all(|p| pages.known.contains_key(p))
        };
        let (mut ahead, mut behind) = (Vec::new(), Vec::new());
        let mut at = i;
        while ahead.len() < range && is_known(self, at) {
            let Some(next) = self.next(list, at, join) else {
                break;
            };
            if !is_known(self, next) {
                break;
            }
            ahead.push(next);
            at = next;
        }
        at = i;
        while behind.len() < range && is_known(self, at.saturating_sub(2)) {
            let Some(prev) = self.prev(list, at, join) else {
                break;
            };
            if !is_known(self, prev) {
                break;
            }
            behind.push(prev);
            at = prev;
        }
        let (toward, back) = if direction < 0 {
            (behind, ahead)
        } else {
            (ahead, behind)
        };
        (interleave(&toward, &back), complete)
    }
}

/// 進む向きを優先し、反対側はその少しあとに挟む（+1, +2, -1, +3, -2, -3）。
fn interleave(toward: &[usize], back: &[usize]) -> Vec<usize> {
    let n = toward.len().max(back.len() + 1);
    (0..n)
        .flat_map(|k| [toward.get(k), k.checked_sub(1).and_then(|k| back.get(k))])
        .flatten()
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_list::ListRules;
    use image::Rgba;

    fn join() -> Join {
        let s = MangaSettings {
            on: true,
            single_first: false,
            ..Default::default()
        };
        s.join(RotateOption::None, Color32::BLACK).unwrap()
    }

    fn page(width: u32, height: u32) -> PageInfo {
        PageInfo {
            width,
            height,
            animated: false,
        }
    }

    /// `l` は横長、`p` は縦長の画像。
    fn folder(pages: &str) -> (tempfile::TempDir, FileList) {
        let dir = tempfile::tempdir().unwrap();
        for (i, c) in pages.chars().enumerate() {
            let (w, h) = if c == 'l' { (30, 20) } else { (20, 30) };
            let path = dir.path().join(format!("{i:02}.png"));
            RgbaImage::new(w, h).save(path).unwrap();
        }
        let list = FileList::open(dir.path(), &ListRules::default()).unwrap();
        (dir, list)
    }

    fn walk(pages: &str, start: usize, forward: bool) -> Vec<usize> {
        walk_with(&join(), pages, start, forward)
    }

    fn walk_with(join: &Join, pages: &str, start: usize, forward: bool) -> Vec<usize> {
        let (_dir, list) = folder(pages);
        let mut p = Pages::default();
        let mut at = start;
        let mut out = vec![at];
        loop {
            let next = if forward {
                p.next(&list, at, join)
            } else {
                p.prev(&list, at, join)
            };
            let Some(next) = next else { return out };
            at = next;
            out.push(at);
        }
    }

    #[test]
    fn fill_color_follows_the_surroundings() {
        let fill = |saved: &str| {
            let mut s: MangaSettings = toml::from_str(saved).unwrap();
            s.on = true;
            s.drop_old_fill_color();
            let join = s.join(RotateOption::None, Color32::from_gray(200));
            join.unwrap().fill_color
        };
        assert_eq!(fill(""), [200; 3]);
        // 前の版の既定の色。
        assert_eq!(fill("fill_color = [24, 24, 24]"), [200; 3]);
        assert_eq!(fill("fill_color = [1, 2, 3]"), [1, 2, 3]);
    }

    #[test]
    fn turns_two_pages_and_keeps_landscape_alone() {
        assert_eq!(walk("pppp", 0, true), [0, 2]);
        assert_eq!(walk("ppppp", 0, true), [0, 2, 4]);
        assert_eq!(walk("plppp", 0, true), [0, 1, 2, 4]);
        assert_eq!(walk("lppp", 3, false), [3, 1, 0]);
        // 1つずらしたあとでも、最初まで戻れる。
        assert_eq!(walk("pppp", 3, false), [3, 1, 0]);
    }

    #[test]
    fn last_page_is_a_spread_when_the_count_is_even() {
        let last = |pages: &str| {
            let (_dir, list) = folder(pages);
            Pages::default().last(&list, &join())
        };
        assert_eq!(last("pppp"), 2);
        assert_eq!(last("ppp"), 2);
        assert_eq!(last("pppl"), 3);
        assert_eq!(last("p"), 0);
    }

    #[test]
    fn first_page_can_stay_alone() {
        let mut j = join();
        j.single_first = true;
        let walk = |pages: &str, start: usize, forward: bool| walk_with(&j, pages, start, forward);
        assert_eq!(walk("ppppp", 0, true), [0, 1, 3]);
        assert_eq!(walk("pppp", 0, true), [0, 1, 3]);
        assert_eq!(walk("ppppp", 3, false), [3, 1, 0]);
        assert_eq!(walk("lpppp", 0, true), [0, 1, 3]);
        assert_eq!(walk("pplppp", 0, true), [0, 1, 2, 3, 5]);
        // 「1つだけ進む」でずらしたあとも、2枚ずつ進み、最初まで戻れる。
        assert_eq!(walk("pppppp", 2, true), [2, 4]);
        assert_eq!(walk("pppppp", 4, false), [4, 2, 1, 0]);
        for (pages, last) in [("p", 0), ("pp", 1), ("ppp", 1), ("pppp", 3), ("ppl", 2)] {
            let (_dir, list) = folder(pages);
            assert_eq!(Pages::default().last(&list, &j), last, "{pages}");
        }
    }

    #[test]
    fn neighbors_wait_for_unknown_sizes() {
        let (_dir, list) = folder("pppppppp");
        let ctx = egui::Context::default();
        let mut p = Pages::default();
        let (found, complete) = p.neighbors(&ctx, &list, 2, &join(), 2, 1);
        assert!(found.is_empty() && !complete);
        while p.known.len() < 8 {
            p.poll();
            std::thread::yield_now();
        }
        let found = p.neighbors(&ctx, &list, 2, &join(), 2, 1);
        assert_eq!(found, (vec![4, 6, 0], true));
        let found = p.neighbors(&ctx, &list, 4, &join(), 2, -1);
        assert_eq!(found, (vec![2, 0, 6], true));
    }

    #[test]
    fn broken_animated_and_huge_files_stay_alone() {
        let j = join();
        let mut anim = page(10, 20);
        anim.animated = true;
        assert!(!j.joins(page(10, 20), anim));
        assert!(j.joins(page(10, 20), page(10, 20)));
        assert!(!j.joins(page(9000, 12000), page(9000, 12000)));
        let (dir, list) = folder("pp");
        std::fs::write(dir.path().join("01.png"), b"not a picture").unwrap();
        assert!(!Pages::default().is_spread(&list, 0, &j));
    }

    #[test]
    fn landscape_is_judged_after_rotation() {
        let mut j = join();
        j.rotate = RotateOption::LandscapeRight;
        assert!(j.joins(page(30, 20), page(20, 30)));
        j.rotate_first = false;
        assert!(!j.joins(page(30, 20), page(20, 30)));
    }

    #[test]
    fn joins_in_reading_order_and_fills_the_gap() {
        let red = RgbaImage::from_pixel(2, 4, Rgba([255, 0, 0, 255]));
        let blue = RgbaImage::from_pixel(1, 2, Rgba([0, 0, 255, 255]));
        let mut j = join();
        j.fill_color = [1, 2, 3];
        let out = j.join(red.clone(), blue.clone());
        assert_eq!(out.dimensions(), (3, 4));
        assert_eq!(out.get_pixel(0, 0).0, [1, 2, 3, 255]);
        assert_eq!(out.get_pixel(0, 1).0, [0, 0, 255, 255]);
        assert_eq!(out.get_pixel(1, 0).0, [255, 0, 0, 255]);
        j.right_to_left = false;
        let out = j.join(red.clone(), blue.clone());
        assert_eq!(out.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(2, 3).0, [1, 2, 3, 255]);
        j.heights = Heights::Smaller;
        assert_eq!(j.join(red.clone(), blue.clone()).dimensions(), (2, 2));
        j.heights = Heights::Larger;
        assert_eq!(j.join(red, blue).dimensions(), (4, 4));
    }
}
