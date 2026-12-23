//! アニメーションの、表示したフレームの覚え（一時停止・コマ送りで前へ戻るため）。
//!
//! 再生中に出したフレームを、上限の量まで新しい順に覚えておく。前のフレームへ戻るときは
//! ここから出し、覚えていないところまで戻るときは、アニメーションを最初から読み直す。

use std::collections::VecDeque;
use std::time::Duration;

use egui::ColorImage;

use crate::anim_stream::StreamFrame;

/// 覚えておく量の上限（バイト）。
pub const HISTORY_BYTES: usize = 192 << 20;

/// 表示した1枚。
#[derive(Clone)]
pub struct ShownFrame {
    pub index: usize,
    pub images: Vec<ColorImage>,
    pub delay: Duration,
}

impl From<StreamFrame> for ShownFrame {
    fn from(f: StreamFrame) -> Self {
        Self {
            index: f.index,
            images: f.images,
            delay: f.delay,
        }
    }
}

impl ShownFrame {
    fn bytes(&self) -> usize {
        self.images.iter().map(|i| i.pixels().len() * 4).sum()
    }
}

/// 表示したフレームの並び。`pos` が今出しているフレーム。
pub struct History {
    frames: VecDeque<ShownFrame>,
    pos: usize,
    bytes: usize,
    limit: usize,
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self {
            frames: VecDeque::new(),
            pos: 0,
            bytes: 0,
            limit,
        }
    }

    pub fn clear(&mut self) {
        self.frames.clear();
        self.pos = 0;
        self.bytes = 0;
    }

    /// 新しく読んだフレームを出したことを覚える。今より先に覚えていたものは捨てる。
    pub fn push(&mut self, frame: ShownFrame) {
        if !self.frames.is_empty() {
            while self.frames.len() > self.pos + 1 {
                if let Some(f) = self.frames.pop_back() {
                    self.bytes -= f.bytes();
                }
            }
        }
        let b = frame.bytes();
        // 1枚だけで上限を超えるなら、覚えない（戻るときは読み直す）。
        if b > self.limit {
            self.clear();
            return;
        }
        self.bytes += b;
        self.frames.push_back(frame);
        while self.bytes > self.limit {
            if let Some(f) = self.frames.pop_front() {
                self.bytes -= f.bytes();
            }
        }
        self.pos = self.frames.len() - 1;
    }

    /// 今出しているフレーム（覚えていれば）。
    pub fn current(&self) -> Option<&ShownFrame> {
        self.frames.get(self.pos)
    }

    /// 前のフレーム（覚えていれば）。
    pub fn back(&mut self) -> Option<&ShownFrame> {
        if self.frames.is_empty() || self.pos == 0 {
            return None;
        }
        self.pos -= 1;
        self.frames.get(self.pos)
    }

    /// 次のフレーム（前へ戻ったあとで、覚えているものがあれば）。
    pub fn forward(&mut self) -> Option<&ShownFrame> {
        if self.pos + 1 >= self.frames.len() {
            return None;
        }
        self.pos += 1;
        self.frames.get(self.pos)
    }

    /// 前へ戻ったあとで、先のフレームを覚えている。
    pub fn has_ahead(&self) -> bool {
        self.pos + 1 < self.frames.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(index: usize, px: usize) -> ShownFrame {
        ShownFrame {
            index,
            images: vec![ColorImage::filled([px, 1], egui::Color32::BLACK)],
            delay: Duration::from_millis(100),
        }
    }

    #[test]
    fn steps_back_and_forward() {
        let mut h = History::new(1 << 20);
        for i in 0..4 {
            h.push(frame(i, 10));
        }
        assert_eq!(h.back().map(|f| f.index), Some(2));
        assert_eq!(h.back().map(|f| f.index), Some(1));
        assert!(h.has_ahead());
        assert_eq!(h.forward().map(|f| f.index), Some(2));
        // 戻った位置から新しく読んだら、先の覚えは捨てる。
        h.push(frame(9, 10));
        assert!(!h.has_ahead());
        assert_eq!(h.back().map(|f| f.index), Some(2));
    }

    #[test]
    fn forgets_oldest_over_limit() {
        // 1枚 40 バイトで、上限は 100 バイト：2枚まで覚える。
        let mut h = History::new(100);
        for i in 0..5 {
            h.push(frame(i, 10));
        }
        assert_eq!(h.back().map(|f| f.index), Some(3));
        assert_eq!(h.back().map(|f| f.index), None);
    }
}
