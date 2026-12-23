//! 画像の編集：変えた画像の段階（元に戻す・やり直し）と、加工（シート No.51・No.62）。
//!
//! 編集を始めるまでは何も持たない。段階ごとに画素の全体を持ち、数とメモリの上限を超えたら、古いものから捨てる。

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use image::imageops;
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::adjust::{self, Adjust};
use crate::color::{self, ToSrgb};
use crate::decode;
use crate::filter;
use crate::print;
use crate::resample::{self, Method, Params, Region};
use crate::save::Profile;
use crate::save::metadata::Metadata;
use crate::select::Area;
use crate::source;

/// 元に戻す・やり直しの設定（シート No.124）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditSettings {
    /// 戻れる回数。0 なら、元に戻す機能を使わない。
    pub undo_steps: u32,
    /// 戻るために使うメモリの上限（MB）。
    pub undo_memory: u32,
    /// 切り取ったところを透明にする。しないなら、`cut_color` で塗る（シート No.125）。
    pub cut_transparent: bool,
    pub cut_color: [u8; 3],
    /// 範囲を選んでいないときの「貼り付け」は、新しい画像にする（シート No.126）。
    pub paste_as_new: bool,
}

impl Default for EditSettings {
    fn default() -> Self {
        Self {
            undo_steps: 20,
            undo_memory: 1024,
            cut_transparent: true,
            cut_color: [255; 3],
            paste_as_new: true,
        }
    }
}

impl EditSettings {
    /// 切り取ったところを塗る色。
    pub fn cut_fill(&self) -> [u8; 4] {
        let [r, g, b] = self.cut_color;
        if self.cut_transparent {
            [0; 4]
        } else {
            [r, g, b, 255]
        }
    }

    fn bytes(&self) -> u64 {
        u64::from(self.undo_memory) << 20
    }
}

/// ダイアログを出さずに行う加工。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quick {
    TurnLeft,
    TurnRight,
    FlipVertical,
    FlipHorizontal,
}

impl Quick {
    /// 翻訳ファイルの名前。
    pub const fn label(self) -> &'static str {
        match self {
            Quick::TurnLeft => "menu-image-turn-left",
            Quick::TurnRight => "menu-image-turn-right",
            Quick::FlipVertical => "menu-image-flip-vertical",
            Quick::FlipHorizontal => "menu-image-flip-horizontal",
        }
    }
}

/// 加工。
#[derive(Debug, Clone)]
pub enum Op {
    Quick(Quick),
    /// 範囲の外を捨てる。
    Crop(Area),
    /// 範囲を1色（sRGB）にする。
    Fill(Area, [u8; 4]),
    /// 範囲の左上に合わせて、画像（sRGB）を重ねる。はみ出す分は捨てる。
    Paste(Area, Arc<RgbaImage>),
    /// 拡大縮小と、解像度の変更。
    Resize(Resize),
    /// 周りに余白を付ける・切り取る。
    Canvas(Canvas),
    /// 時計回りに、この角度だけ回す。広がった所の色（sRGB）。
    Rotate(f64, [u8; 4]),
    /// 色の調整、シャープ、ぼかし。範囲を選んでいれば、その中だけ。
    Adjust(Option<Area>, Adjust),
}

#[derive(Debug, Clone)]
pub struct Resize {
    pub width: u32,
    pub height: u32,
    pub shrink: Method,
    pub enlarge: Method,
    pub linear_light: bool,
    /// 縮小したあと、ぼけた分を少しだけ戻す。
    pub sharpen: bool,
    /// 新しい解像度。None なら変えない。
    pub dpi: Option<(f32, f32)>,
}

#[derive(Debug, Clone)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    /// 元の画像の左上を置く所。
    pub x: i64,
    pub y: i64,
    pub background: [u8; 4],
}

impl Op {
    /// 画素の位置が変わる（それまでの選択範囲は使えない）。
    pub fn moves_pixels(&self) -> bool {
        match self {
            Op::Fill(..) | Op::Paste(..) | Op::Adjust(..) => false,
            Op::Quick(_) | Op::Crop(_) | Op::Resize(_) | Op::Canvas(_) | Op::Rotate(..) => true,
        }
    }
}

/// 編集のどこかの段階。
#[derive(Clone)]
pub struct State {
    /// 段階ごとに違う番号（1 から）。画面用の縮小などが、どの段階のものかを見分ける。
    pub id: u64,
    /// 90° の回転と反転だけでは変わらない番号。同じままなら、保存しないで離れるときに尋ねない設定がある。
    content: u64,
    /// ファイルの色のままの画素。
    pub image: Arc<RgbaImage>,
    pub dpi: Option<(f32, f32)>,
}

fn new_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl State {
    pub fn new(image: Arc<RgbaImage>, dpi: Option<(f32, f32)>) -> Self {
        let id = new_id();
        Self {
            id,
            content: id,
            image,
            dpi,
        }
    }

    /// 加工した次の段階。
    pub fn apply(&self, op: &Op, doc: &Document) -> Self {
        let mut next = Self::new(self.image.clone(), self.dpi);
        // sRGB の画素を、ファイルの色に直す。
        let own_colors = |image: &mut RgbaImage| {
            if let Some(profile) = &doc.profile {
                color::rgba_from_srgb(image, &profile.color);
            }
        };
        let own_color = |color: [u8; 4]| {
            let mut one = RgbaImage::from_pixel(1, 1, Rgba(color));
            own_colors(&mut one);
            *one.get_pixel(0, 0)
        };
        match op {
            Op::Quick(quick) => {
                let img = &*self.image;
                next.image = Arc::new(match quick {
                    Quick::TurnLeft => imageops::rotate270(img),
                    Quick::TurnRight => imageops::rotate90(img),
                    Quick::FlipVertical => imageops::flip_vertical(img),
                    Quick::FlipHorizontal => imageops::flip_horizontal(img),
                });
                if matches!(quick, Quick::TurnLeft | Quick::TurnRight) {
                    next.dpi = self.dpi.map(|(x, y)| (y, x));
                }
                next.content = self.content;
            }
            Op::Crop(a) => {
                let part = imageops::crop_imm(&*self.image, a.x, a.y, a.width, a.height);
                next.image = Arc::new(part.to_image());
            }
            Op::Fill(a, color) => {
                let color = own_color(*color);
                let mut image = (*self.image).clone();
                for row in image.rows_mut().skip(a.y as usize).take(a.height as usize) {
                    let part = row.skip(a.x as usize).take(a.width as usize);
                    part.for_each(|p| *p = color);
                }
                next.image = Arc::new(image);
            }
            Op::Paste(a, pasted) => {
                let (width, height) = (pasted.width().min(a.width), pasted.height().min(a.height));
                let mut part = imageops::crop_imm(&**pasted, 0, 0, width, height).to_image();
                own_colors(&mut part);
                let mut image = (*self.image).clone();
                for (x, y, p) in part.enumerate_pixels() {
                    let under = image.get_pixel_mut(a.x + x, a.y + y);
                    under.0 = over(p.0, under.0);
                }
                next.image = Arc::new(image);
            }
            Op::Resize(r) => {
                next.dpi = r.dpi.or(self.dpi);
                next.image = resized(&self.image, r);
            }
            Op::Canvas(c) => {
                let mut image = RgbaImage::from_pixel(c.width, c.height, own_color(c.background));
                imageops::replace(&mut image, &*self.image, c.x, c.y);
                next.image = Arc::new(image);
            }
            Op::Rotate(degrees, background) => {
                let background = own_color(*background).0;
                next.image = Arc::new(filter::rotate(&self.image, *degrees, background));
            }
            Op::Adjust(area, adjust) => {
                next.image = Arc::new(adjust::run(&self.image, *area, adjust));
            }
        }
        next
    }

    fn bytes(&self) -> u64 {
        self.image.as_raw().len() as u64
    }
}

fn resized(image: &Arc<RgbaImage>, r: &Resize) -> Arc<RgbaImage> {
    let (width, height) = image.dimensions();
    if (r.width, r.height) == (width, height) {
        return image.clone();
    }
    let shrinks = r.width < width || r.height < height;
    let method = if shrinks { r.shrink } else { r.enlarge };
    let params = Params {
        dst_width: r.width,
        dst_height: r.height,
        region: Region::full(r.width, r.height),
        method,
        linear_light: r.linear_light,
    };
    let out = resample::resize(image, &params);
    Arc::new(match shrinks && r.sharpen && method != Method::Simple {
        true => filter::sharpen(&out, 0.5, 0.6, 0.0),
        false => out,
    })
}

/// 画素 `top` を `under` に重ねる。
fn over(top: [u8; 4], under: [u8; 4]) -> [u8; 4] {
    let (a, b) = (u32::from(top[3]), u32::from(under[3]));
    if a == 255 || b == 0 {
        return top;
    }
    // 不透明度の 255 倍で計算する。
    let rest = b * (255 - a);
    let alpha = a * 255 + rest;
    let mix = |i: usize| {
        let sum = u32::from(top[i]) * a * 255 + u32::from(under[i]) * rest;
        ((sum + alpha / 2) / alpha) as u8
    };
    [mix(0), mix(1), mix(2), ((alpha + 127) / 255) as u8]
}

/// 編集している画像の、段階によらないもの。
#[derive(Clone, Default)]
pub struct Document {
    /// 画素が sRGB でないときの、色の情報。
    pub profile: Option<Profile>,
    pub metadata: Metadata,
    /// 元のファイルの更新日時。
    pub modified: Option<SystemTime>,
    /// アニメーションの、1枚のフレームを取り出したもの。
    pub animated: bool,
    /// 1色あたり 16 ビットのファイルだった。
    pub deep: bool,
}

impl Document {
    /// 表示するための、sRGB の画素。
    pub fn shown(&self, image: &Arc<RgbaImage>) -> Arc<RgbaImage> {
        let Some(profile) = &self.profile else {
            return image.clone();
        };
        let mut shown = (**image).clone();
        if let Some(color) = ToSrgb::new(&profile.color) {
            let stride = shown.width() as usize * 4;
            // 何行かずつまとめて、変換を写す手間を減らす。
            filter::for_rows(&mut shown, stride * 16, |_, rows| {
                color.clone().apply(rows);
            });
        }
        Arc::new(shown)
    }

    /// 表示するための色に直す変換。直さなくてよければ None。
    pub fn to_srgb(&self) -> Option<ToSrgb> {
        ToSrgb::new(&self.profile.as_ref()?.color)
    }
}

/// 表示中の画像を、編集できるようにする。`shown` は表示している画素（sRGB）、`turns` は
/// 回転オプションで回した回数、`plain` は1つのファイルの静止画をそのまま出しているか。
pub fn open(
    path: &Path,
    plain: bool,
    turns: u8,
    animated: bool,
    shown: impl FnOnce() -> Result<Arc<RgbaImage>, String>,
) -> Result<(Document, State), String> {
    let mut doc = Document {
        modified: source::metadata(path).ok().and_then(|m| m.modified),
        ..Default::default()
    };
    let mut native = None;
    let mut dpi = None;
    if (plain || animated)
        && let Ok(bytes) = source::read(path)
    {
        doc.metadata = Metadata::read(&bytes);
        doc.deep = bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(24) == Some(&16);
        dpi = print::known_dpi(path).map(|(x, y)| if turns % 2 == 1 { (y, x) } else { (x, y) });
        // GIF は、1周読み終えるまでアニメーションか分からないので、ファイルで確かめる。
        doc.animated = animated && decode::probe(path).is_none_or(|p| p.animated);
        if plain && let Some(profile) = decode::embedded_profile(&bytes) {
            let image = decode::decode_native(&bytes)?;
            native = Some(Arc::new(crate::loader::rotate(image, turns)));
            doc.profile = Some(profile);
        }
    }
    let image = match native {
        Some(image) => image,
        None => shown()?,
    };
    Ok((doc, State::new(image, dpi)))
}

/// 編集中の画像。
pub struct Edit {
    pub doc: Arc<Document>,
    states: VecDeque<State>,
    /// 今の段階。
    at: usize,
    /// 保存してある段階。
    saved: (u64, u64),
    /// 編集を始めたときの大きさ。
    pub original: (u32, u32),
}

impl Edit {
    pub fn new(doc: Arc<Document>, first: State) -> Self {
        Self {
            doc,
            saved: (first.id, first.content),
            original: first.image.dimensions(),
            states: VecDeque::from([first]),
            at: 0,
        }
    }

    pub fn state(&self) -> &State {
        &self.states[self.at]
    }

    pub fn undone(&self) -> Option<&State> {
        self.states.get(self.at.checked_sub(1)?)
    }

    pub fn redone(&self) -> Option<&State> {
        self.states.get(self.at + 1)
    }

    /// その段階に移る（元に戻す・やり直し）。
    pub fn go_to(&mut self, id: u64) {
        if let Some(at) = self.states.iter().position(|s| s.id == id) {
            self.at = at;
        }
    }

    /// 新しい段階に進む。やり直しの分は捨て、上限を超えた古いものも捨てる。
    /// 大きなメモリの解放は時間がかかるので、捨てるものは返す。
    pub fn push(&mut self, state: State, limits: &EditSettings) -> Vec<State> {
        let mut dropped: Vec<State> = self.states.drain(self.at + 1..).collect();
        self.states.push_back(state);
        self.at += 1;
        dropped.extend(self.trim(limits));
        dropped
    }

    fn trim(&mut self, limits: &EditSettings) -> Vec<State> {
        let mut dropped = Vec::new();
        while self.at > 0 {
            // 画素を分け合っている段階は、1つと数える。
            let states = self.states.range(..=self.at);
            let next = self.states.range(1..=self.at);
            let pairs = states.zip(next);
            let own = pairs.filter(|(a, b)| !Arc::ptr_eq(&a.image, &b.image));
            let bytes: u64 = own.map(|(a, _)| a.bytes()).sum();
            if self.at <= limits.undo_steps as usize && bytes <= limits.bytes() {
                break;
            }
            dropped.extend(self.states.pop_front());
            self.at -= 1;
        }
        dropped
    }

    /// 保存していない変更があるか。
    pub fn is_changed(&self) -> bool {
        self.state().id != self.saved.0
    }

    /// 保存しないで離れると、失って困る変更があるか。`but_turns` なら、90° の回転と反転だけのときは除く。
    pub fn needs_saving(&self, but_turns: bool) -> bool {
        self.is_changed() && !(but_turns && self.state().content == self.saved.1)
    }

    /// この段階を保存した。
    pub fn set_saved(&mut self, state: &State) {
        self.saved = (state.id, state.content);
    }

    /// 元のファイルとして、保存したあとのものを覚える。
    pub fn set_file(&mut self, modified: Option<SystemTime>) {
        let doc = Arc::make_mut(&mut self.doc);
        doc.modified = modified;
        doc.animated = false;
        doc.deep = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32) -> Arc<RgbaImage> {
        Arc::new(RgbaImage::from_fn(width, height, |x, y| {
            Rgba([x as u8, y as u8, 0, 255])
        }))
    }

    fn turned(state: &State, quick: Quick) -> State {
        state.apply(&Op::Quick(quick), &Document::default())
    }

    #[test]
    fn turning_and_flipping() {
        let first = State::new(image(3, 2), Some((100.0, 200.0)));
        let right = turned(&first, Quick::TurnRight);
        assert_eq!(right.image.dimensions(), (2, 3));
        assert_eq!(right.image.get_pixel(1, 0).0, [0, 0, 0, 255]);
        assert_eq!(right.dpi, Some((200.0, 100.0)));
        let back = turned(&right, Quick::TurnLeft);
        assert_eq!((&back.image, back.dpi), (&first.image, first.dpi));
        let flipped = turned(&first, Quick::FlipVertical);
        assert_eq!(flipped.image.get_pixel(0, 0).0, [0, 1, 0, 255]);
        let flipped = turned(&first, Quick::FlipHorizontal);
        assert_eq!(flipped.image.get_pixel(0, 0).0, [2, 0, 0, 255]);
    }

    #[test]
    fn cropping_filling_and_pasting() {
        let first = State::new(image(6, 5), Some((72.0, 72.0)));
        let area = |x, y, width, height| Area {
            x,
            y,
            width,
            height,
        };
        let doc = Document::default();
        let cropped = first.apply(&Op::Crop(area(2, 1, 3, 4)), &doc);
        assert_eq!(cropped.image.dimensions(), (3, 4));
        assert_eq!(cropped.image.get_pixel(0, 0).0, [2, 1, 0, 255]);
        assert_eq!(cropped.dpi, first.dpi);
        let filled = first.apply(&Op::Fill(area(4, 3, 2, 2), [9; 4]), &doc);
        let count = filled.image.pixels().filter(|p| p.0 == [9; 4]).count();
        assert_eq!((count, filled.image.get_pixel(5, 4).0), (4, [9; 4]));
        // 範囲より大きい画像は、入る分だけ。
        let big = Arc::new(RgbaImage::from_pixel(50, 50, Rgba([200, 0, 0, 255])));
        let pasted = first.apply(&Op::Paste(area(1, 1, 2, 3), big), &doc);
        let count = pasted.image.pixels().filter(|p| p[0] == 200).count();
        assert_eq!((count, pasted.image.dimensions()), (6, (6, 5)));
    }

    #[test]
    fn resizing_and_canvas() {
        let first = State::new(image(6, 4), Some((72.0, 72.0)));
        let doc = Document::default();
        let mut r = Resize {
            width: 3,
            height: 2,
            shrink: Method::Integra,
            enlarge: Method::Simple,
            linear_light: false,
            sharpen: true,
            dpi: None,
        };
        let out = first.apply(&Op::Resize(r.clone()), &doc);
        assert_eq!((out.image.dimensions(), out.dpi), ((3, 2), first.dpi));
        (r.width, r.height, r.dpi) = (6, 4, Some((300.0, 300.0)));
        let out = first.apply(&Op::Resize(r), &doc);
        assert!(
            Arc::ptr_eq(&out.image, &first.image),
            "解像度だけなら、画素は分け合う"
        );
        assert_eq!(out.dpi, Some((300.0, 300.0)));
        let canvas = Canvas {
            width: 5,
            height: 8,
            x: -1,
            y: 2,
            background: [9, 8, 7, 255],
        };
        let out = first.apply(&Op::Canvas(canvas), &doc);
        assert_eq!(out.image.dimensions(), (5, 8));
        assert_eq!(out.image.get_pixel(0, 1).0, [9, 8, 7, 255]);
        assert_eq!(out.image.get_pixel(0, 2).0, [1, 0, 0, 255]);
        assert_eq!(out.image.get_pixel(4, 5).0, [5, 3, 0, 255]);
        assert_eq!(out.image.get_pixel(4, 6).0, [9, 8, 7, 255]);
    }

    #[test]
    fn transparent_pixels_are_blended() {
        assert_eq!(over([1, 2, 3, 0], [9, 9, 9, 255]), [9, 9, 9, 255]);
        assert_eq!(over([1, 2, 3, 0], [0; 4]), [1, 2, 3, 0]);
        assert_eq!(over([200, 0, 0, 128], [0, 0, 100, 255]), [100, 0, 50, 255]);
        assert_eq!(over([200, 0, 0, 128], [0, 0, 100, 128]), [134, 0, 33, 192]);
    }

    #[test]
    fn undo_and_redo() {
        let limits = EditSettings::default();
        let first = State::new(image(3, 2), None);
        let mut edit = Edit::new(Arc::default(), first.clone());
        assert!(edit.undone().is_none() && edit.redone().is_none());
        let second = turned(&first, Quick::TurnRight);
        assert!(edit.push(second.clone(), &limits).is_empty());
        assert!(edit.is_changed() && edit.needs_saving(false));
        assert!(!edit.needs_saving(true), "回しただけ");
        edit.go_to(edit.undone().unwrap().id);
        assert!(!edit.is_changed());
        assert_eq!(edit.redone().unwrap().id, second.id);
        // 新しく変えると、やり直しは無くなる。
        let third = State::new(image(5, 5), None);
        assert_eq!(edit.push(third.clone(), &limits)[0].id, second.id);
        assert!(edit.redone().is_none() && edit.needs_saving(true));
        edit.set_saved(&third);
        assert!(!edit.is_changed());
        edit.go_to(first.id);
        assert!(edit.needs_saving(true), "保存したあとで戻った");
    }

    #[test]
    fn old_states_are_dropped() {
        let push = |limits: EditSettings, count: usize| {
            let mut edit = Edit::new(Arc::default(), State::new(image(512, 512), None));
            for _ in 0..count {
                edit.push(State::new(image(512, 512), None), &limits);
            }
            assert_eq!(edit.at, edit.states.len() - 1);
            edit.at
        };
        let limits = |undo_steps, undo_memory| EditSettings {
            undo_steps,
            undo_memory,
            ..Default::default()
        };
        assert_eq!(push(limits(3, 1024), 5), 3);
        assert_eq!(push(limits(20, 2), 5), 2, "1枚で 1 MB");
        assert_eq!(push(limits(0, 1024), 2), 0);
        assert_eq!(push(limits(20, 0), 2), 0);
    }

    #[test]
    fn native_colors_are_kept_for_saving() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p3.png");
        let color = moxcms::ColorProfile::new_display_p3();
        let icc = color.encode().unwrap();
        let profile = Profile { icc, color };
        let raw = RgbaImage::from_fn(9, 4, |x, _| Rgba([200, x as u8 * 20, 30, 255]));
        let content = crate::save::Content {
            image: &raw,
            profile: Some(&profile),
            dpi: Some((144.0, 72.0)),
            metadata: None,
        };
        let format = crate::save::Format::Png;
        let bytes = crate::save::encode(&content, format, &Default::default()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let read = || Err("表示用の画素は使わない".to_owned());
        let (doc, state) = open(&path, true, 1, false, read).unwrap();
        assert_eq!(*state.image, imageops::rotate90(&raw));
        assert_eq!(
            state.dpi.map(|(x, y)| (x.round(), y.round())),
            Some((72.0, 144.0))
        );
        let shown = decode::decode(&path, false).unwrap().first.image;
        assert_eq!(*doc.shown(&state.image), imageops::rotate90(&shown));
        assert_ne!(shown, raw);
    }
}
