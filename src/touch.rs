//! タッチ画面のジェスチャー（シート No.206）。1本指のスワイプと長押しを見分ける。
//! 1本指のタップとドラッグは、左ボタンの操作として届く。2本指の拡大縮小は egui が計算する。

use egui::{Pos2, TouchId, TouchPhase};

/// スワイプとみなす、横に動いた長さ（論理ピクセル）と、かけてよい時間。
const SWIPE_DISTANCE: f32 = 60.0;
const SWIPE_SECONDS: f64 = 0.8;
/// 長押しとみなす時間。egui がクリックとみなす時間より長くして、指を離したときに
/// 出したメニューが閉じないようにする。
const LONG_PRESS_SECONDS: f64 = 0.85;
/// 長押しの間に、動いてもよい長さ。
const LONG_PRESS_SLACK: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swipe {
    Left,
    Right,
}

/// 画像が、表示領域の左・右にはみ出しているか。はみ出している向きへは、スワイプでスクロールする。
#[derive(Debug, Clone, Copy, Default)]
pub struct Room {
    pub left: bool,
    pub right: bool,
}

/// 最初の指が触れてから、すべての指が離れるまで。
#[derive(Debug)]
struct Gesture {
    start: Pos2,
    pos: Pos2,
    time: f64,
    room: Room,
    /// 2本目の指が触れたか、長押しに使った。
    used: bool,
    /// 長押しとみなせないほど動いた。
    moved: bool,
}

#[derive(Debug, Default)]
pub struct Touch {
    fingers: Vec<TouchId>,
    gesture: Option<Gesture>,
}

impl Touch {
    /// 指が触れている。
    pub fn is_active(&self) -> bool {
        !self.fingers.is_empty()
    }

    pub fn is_multi(&self) -> bool {
        self.fingers.len() > 1
    }

    /// 指が動いた。`room` は、触れたときにだけ見る。
    pub fn event(
        &mut self,
        id: TouchId,
        phase: TouchPhase,
        pos: Pos2,
        now: f64,
        room: Room,
    ) -> Option<Swipe> {
        match phase {
            TouchPhase::Start => {
                self.fingers.push(id);
                match &mut self.gesture {
                    Some(g) => g.used = true,
                    None => {
                        self.gesture = Some(Gesture {
                            start: pos,
                            pos,
                            time: now,
                            room,
                            used: false,
                            moved: false,
                        });
                    }
                }
                None
            }
            TouchPhase::Move => {
                if let Some(g) = &mut self.gesture {
                    g.pos = pos;
                    g.moved |= g.start.distance(pos) > LONG_PRESS_SLACK;
                }
                None
            }
            TouchPhase::End | TouchPhase::Cancel => {
                self.fingers.retain(|f| *f != id);
                if self.is_active() {
                    return None;
                }
                let g = self.gesture.take()?;
                let d = pos - g.start;
                let in_time = now - g.time <= SWIPE_SECONDS;
                if phase == TouchPhase::Cancel
                    || g.used
                    || !in_time
                    || d.x.abs() < SWIPE_DISTANCE
                    || d.x.abs() < d.y.abs() * 2.0
                {
                    return None;
                }
                // 指を左に動かすと、右にはみ出した部分が出てくる。
                if d.x < 0.0 {
                    (!g.room.right).then_some(Swipe::Left)
                } else {
                    (!g.room.left).then_some(Swipe::Right)
                }
            }
        }
    }

    /// 長押しになっていれば、その位置を1回だけ返す。
    pub fn long_press(&mut self, now: f64) -> Option<Pos2> {
        let g = self.gesture.as_mut()?;
        if g.used || g.moved || now - g.time < LONG_PRESS_SECONDS {
            return None;
        }
        g.used = true;
        Some(g.pos)
    }

    /// 長押しになるまでの残りの時間（秒）。
    pub fn long_press_in(&self, now: f64) -> Option<f64> {
        let g = self.gesture.as_ref().filter(|g| !g.used && !g.moved)?;
        Some((g.time + LONG_PRESS_SECONDS - now).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn swipe(to: Pos2, seconds: f64, room: Room) -> Option<Swipe> {
        let mut t = Touch::default();
        let id = TouchId(1);
        t.event(id, TouchPhase::Start, pos2(200.0, 200.0), 1.0, room);
        t.event(id, TouchPhase::Move, to, 1.1, Room::default());
        t.event(id, TouchPhase::End, to, 1.0 + seconds, Room::default())
    }

    #[test]
    fn swipes_need_distance_speed_and_direction() {
        let none = Room::default();
        assert_eq!(swipe(pos2(100.0, 210.0), 0.2, none), Some(Swipe::Left));
        assert_eq!(swipe(pos2(300.0, 210.0), 0.2, none), Some(Swipe::Right));
        assert_eq!(swipe(pos2(170.0, 200.0), 0.2, none), None);
        assert_eq!(swipe(pos2(100.0, 200.0), 2.0, none), None);
        assert_eq!(swipe(pos2(100.0, 300.0), 0.2, none), None);
    }

    #[test]
    fn swipes_scroll_first_when_the_image_overflows() {
        let right = Room {
            left: false,
            right: true,
        };
        assert_eq!(swipe(pos2(100.0, 200.0), 0.2, right), None);
        assert_eq!(swipe(pos2(300.0, 200.0), 0.2, right), Some(Swipe::Right));
    }

    #[test]
    fn two_fingers_are_not_a_swipe() {
        let mut t = Touch::default();
        let (a, b, none) = (TouchId(1), TouchId(2), Room::default());
        t.event(a, TouchPhase::Start, pos2(200.0, 200.0), 0.0, none);
        t.event(b, TouchPhase::Start, pos2(300.0, 200.0), 0.0, none);
        assert!(t.is_multi());
        let end = pos2(50.0, 200.0);
        assert_eq!(t.event(b, TouchPhase::End, end, 0.1, none), None);
        assert_eq!(t.event(a, TouchPhase::End, end, 0.1, none), None);
        assert!(!t.is_active());
    }

    #[test]
    fn long_press_fires_once_and_only_when_still() {
        let mut t = Touch::default();
        let p = pos2(50.0, 50.0);
        t.event(TouchId(1), TouchPhase::Start, p, 0.0, Room::default());
        assert_eq!(t.long_press(0.5), None);
        assert_eq!(t.long_press(0.9), Some(p));
        assert_eq!(t.long_press(1.0), None);
        let mut t = Touch::default();
        t.event(TouchId(1), TouchPhase::Start, p, 0.0, Room::default());
        let away = pos2(90.0, 50.0);
        t.event(TouchId(1), TouchPhase::Move, away, 0.1, Room::default());
        assert_eq!(t.long_press(1.0), None);
    }
}
