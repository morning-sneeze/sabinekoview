//! 画像の編集：変えた画像の段階（元に戻す・やり直し）と、加工（シート No.51・No.62）。
//!
//! 編集を始めるまでは何も持たない。段階ごとに画素の全体を持ち、数とメモリの上限を超えたら、古いものから捨てる。

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use image::RgbaImage;
use image::imageops;
use serde::{Deserialize, Serialize};

use crate::color;
use crate::decode;
use crate::print;
use crate::save::Profile;
use crate::save::metadata::Metadata;
use crate::source;

/// 元に戻す・やり直しの設定（シート No.124）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditSettings {
    /// 戻れる回数。0 なら、元に戻す機能を使わない。
    pub undo_steps: u32,
    /// 戻るために使うメモリの上限（MB）。
    pub undo_memory: u32,
}

impl Default for EditSettings {
    fn default() -> Self {
        Self {
            undo_steps: 20,
            undo_memory: 1024,
        }
    }
}

impl EditSettings {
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
}

/// 編集のどこかの段階。
#[derive(Clone)]
pub struct State {
    /// 段階ごとに違う番号（1 から）。画面用の縮小などが、どの段階のものかを見分ける。
    pub id: u64,
    /// 90° の回転と反転だけでは変わらない番号。これだけが違うときは、保存しないで離れるときに尋ねない。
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
    pub fn apply(&self, op: &Op) -> Self {
        let mut next = Self::new(self.image.clone(), self.dpi);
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
        }
        next
    }

    fn bytes(&self) -> u64 {
        self.image.as_raw().len() as u64
    }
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
        color::rgba_to_srgb(&mut shown, &profile.color);
        Arc::new(shown)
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
}

impl Edit {
    pub fn new(doc: Arc<Document>, first: State) -> Self {
        Self {
            doc,
            saved: (first.id, first.content),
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

    /// 保存しないで離れると、失って困る変更（90° の回転と反転のほか）があるか。
    pub fn needs_saving(&self) -> bool {
        self.state().content != self.saved.1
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
    use image::Rgba;

    fn image(width: u32, height: u32) -> Arc<RgbaImage> {
        Arc::new(RgbaImage::from_fn(width, height, |x, y| {
            Rgba([x as u8, y as u8, 0, 255])
        }))
    }

    fn turned(state: &State, quick: Quick) -> State {
        state.apply(&Op::Quick(quick))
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
    fn undo_and_redo() {
        let limits = EditSettings::default();
        let first = State::new(image(3, 2), None);
        let mut edit = Edit::new(Arc::default(), first.clone());
        assert!(edit.undone().is_none() && edit.redone().is_none());
        let second = turned(&first, Quick::TurnRight);
        assert!(edit.push(second.clone(), &limits).is_empty());
        assert!(edit.is_changed() && !edit.needs_saving(), "回しただけ");
        edit.go_to(edit.undone().unwrap().id);
        assert!(!edit.is_changed());
        assert_eq!(edit.redone().unwrap().id, second.id);
        // 新しく変えると、やり直しは無くなる。
        let third = State::new(image(5, 5), None);
        assert_eq!(edit.push(third.clone(), &limits)[0].id, second.id);
        assert!(edit.redone().is_none() && edit.needs_saving());
        edit.set_saved(&third);
        assert!(!edit.is_changed());
        edit.go_to(first.id);
        assert!(edit.needs_saving(), "保存したあとで戻った");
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
