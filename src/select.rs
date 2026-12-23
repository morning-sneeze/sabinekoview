//! 加工する範囲の選択（シート No.52・No.53）。画像の画素で考え、画面の座標は使わない。

use egui::{CursorIcon, Pos2, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

/// 端やかどをつかめる幅（論理ピクセル）。
const GRAB: f32 = 6.0;
/// 大きさを変えるためのハンドルの大きさと、その外側でもつかめる幅（論理ピクセル）。画像の倍率では変わらない。
const HANDLE: f32 = 9.0;
const HANDLE_GRAB: f32 = 4.0;
/// 辺の長さがこれより短ければ、重ならないよう、真ん中のハンドルを出さない。
const HANDLE_ROOM: f32 = HANDLE * 4.0;

/// 画像の中の範囲（画素）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    pub fn full(width: u32, height: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    /// 右端と下端の、範囲に入る最後の画素。
    pub fn last(&self) -> (u32, u32) {
        (self.x + self.width - 1, self.y + self.height - 1)
    }

    /// 大きさ `size` の画像の中に収まっているか。
    pub fn fits(&self, size: (u32, u32)) -> bool {
        let inside = |start: u32, len: u32, max: u32| len > 0 && start <= max && len <= max - start;
        inside(self.x, self.width, size.0) && inside(self.y, self.height, size.1)
    }

    /// 画面の `rect` に出している、大きさ `size` の画像の中での場所。
    pub fn on_screen(&self, rect: Rect, size: (u32, u32)) -> Rect {
        let scale = rect.size() / vec2(size.0 as f32, size.1 as f32);
        let min = rect.min + vec2(self.x as f32, self.y as f32) * scale;
        Rect::from_min_size(min, vec2(self.width as f32, self.height as f32) * scale)
    }
}

/// 選択範囲の単位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Unit {
    Free,
    /// この大きさの正方形のます目ごと。
    Square(u32),
    /// 設定した大きさごと。
    Custom,
}

impl Unit {
    pub const ALL: [Unit; 7] = [
        Unit::Free,
        Unit::Square(2),
        Unit::Square(4),
        Unit::Square(8),
        Unit::Square(16),
        Unit::Square(32),
        Unit::Custom,
    ];
}

/// 「カスタム」の単位（横と縦）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomUnit {
    pub start: [u32; 2],
    pub size: [u32; 2],
}

impl Default for CustomUnit {
    fn default() -> Self {
        Self {
            start: [8, 8],
            size: [8, 8],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectSettings {
    pub unit: Unit,
    pub custom: CustomUnit,
}

impl Default for SelectSettings {
    fn default() -> Self {
        Self {
            unit: Unit::Free,
            custom: CustomUnit::default(),
        }
    }
}

impl SelectSettings {
    /// 始点と大きさの単位。
    fn steps(&self) -> CustomUnit {
        let all = |n: u32| CustomUnit {
            start: [n; 2],
            size: [n; 2],
        };
        match self.unit {
            Unit::Free => all(1),
            Unit::Square(n) => all(n.max(1)),
            Unit::Custom => CustomUnit {
                start: self.custom.start.map(|n| n.max(1)),
                size: self.custom.size.map(|n| n.max(1)),
            },
        }
    }

    /// 画面に出す、単位の大きさ。自由に選べるなら None。
    pub fn label(&self) -> Option<String> {
        let steps = self.steps();
        let size = |[w, h]: [u32; 2]| format!("{w} × {h}");
        match self.unit {
            Unit::Free => None,
            Unit::Custom if steps.start != steps.size => {
                Some(format!("{} / {}", size(steps.start), size(steps.size)))
            }
            _ => Some(size(steps.size)),
        }
    }
}

/// 画素 `anchor` から `to` までを含む、単位に合わせた範囲（始まりと長さ）。
fn span(anchor: u32, to: u32, start_step: u32, size_step: u32, max: u32) -> (u32, u32) {
    let start = anchor.min(to) / start_step * start_step;
    let needed = anchor.max(to) + 1 - start;
    let room = max - start;
    let size = needed.div_ceil(size_step) * size_step;
    let size = if size > room {
        room / size_step * size_step
    } else {
        size
    };
    // 1ますも入らない所では、画像の端までにする。
    (start, if size == 0 { room } else { size })
}

/// 横か縦の、どちらの端をつかんでいるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    None,
    Min,
    Max,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grip {
    /// 新しく選ぶ。
    New,
    /// 範囲を動かす。
    Move,
    /// 端かかどを動かす。
    Resize(Edge, Edge),
}

struct Drag {
    grip: Grip,
    /// 押したところ（画像の画素。小数）。
    from: Vec2,
    /// 押したときの範囲。
    area: Option<Area>,
    /// 動かし始めた。
    moved: bool,
    /// 動かさずに離しても、選択をやめない。
    keep: bool,
}

impl Drag {
    /// 反対の端を越えて動かしていれば、つかんでいる端も逆にしたもの（カーソルの形のため）。
    fn grip_now(&self, now: Option<Area>) -> Grip {
        let (Grip::Resize(x, y), Some(old), Some(now)) = (self.grip, self.area, now) else {
            return self.grip;
        };
        let turned = |edge: Edge, old: (u32, u32), now: (u32, u32)| match edge {
            Edge::Min if now.1 > old.1 => Edge::Max,
            Edge::Max if now.0 < old.0 => Edge::Min,
            edge => edge,
        };
        let (last, now_last) = (old.last(), now.last());
        Grip::Resize(
            turned(x, (old.x, last.0), (now.x, now_last.0)),
            turned(y, (old.y, last.1), (now.y, now_last.1)),
        )
    }
}

/// 選択モードの状態。
#[derive(Default)]
pub struct Selection {
    pub on: bool,
    area: Option<Area>,
    drag: Option<Drag>,
}

impl Selection {
    pub fn area(&self) -> Option<Area> {
        self.area
    }

    pub fn set(&mut self, area: Option<Area>) {
        self.area = area;
        self.drag = None;
    }

    /// 選択モードを終える。
    pub fn leave(&mut self) {
        *self = Self::default();
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// `clip` は、画像を出す所（ハンドルが隠れないように寄せるため）。
    fn grip_at(&self, at: Pos2, rect: Rect, size: (u32, u32), clip: Rect) -> Grip {
        let Some(area) = self.area else {
            return Grip::New;
        };
        let r = area.on_screen(rect, size);
        let handles = handles(r, clip);
        let handle = |grab: f32| {
            let mut near = handles.iter().filter(|h| h.rect.expand(grab).contains(at));
            near.next().map(|h| Grip::Resize(h.x, h.y))
        };
        // とても小さい範囲では、ハンドルより、中をつかんで動かすほうを先にする。
        let roomy = r.width() >= HANDLE_ROOM && r.height() >= HANDLE_ROOM;
        if let Some(grip) = handle(0.0).filter(|_| roomy) {
            return grip;
        }
        if !r.expand(GRAB).contains(at) {
            return handle(HANDLE_GRAB).unwrap_or(Grip::New);
        }
        // 小さい範囲でも動かせるよう、内側でつかむ幅は狭くする。
        let edge = |v: f32, min: f32, max: f32| {
            let inner = GRAB.min((max - min) / 4.0);
            if v < min + inner {
                Edge::Min
            } else if v > max - inner {
                Edge::Max
            } else {
                Edge::None
            }
        };
        match (edge(at.x, r.min.x, r.max.x), edge(at.y, r.min.y, r.max.y)) {
            (Edge::None, Edge::None) => Grip::Move,
            (x, y) => handle(HANDLE_GRAB).unwrap_or(Grip::Resize(x, y)),
        }
    }

    /// `at` にあるときのカーソルの形。
    pub fn cursor(&self, at: Pos2, rect: Rect, size: (u32, u32), clip: Rect) -> CursorIcon {
        let grip = match &self.drag {
            Some(drag) => drag.grip_now(self.area),
            None => self.grip_at(at, rect, size, clip),
        };
        match grip {
            Grip::New | Grip::Resize(Edge::None, Edge::None) => CursorIcon::Crosshair,
            Grip::Move => CursorIcon::Move,
            Grip::Resize(_, Edge::None) => CursorIcon::ResizeHorizontal,
            Grip::Resize(Edge::None, _) => CursorIcon::ResizeVertical,
            Grip::Resize(Edge::Min, Edge::Min) | Grip::Resize(Edge::Max, Edge::Max) => {
                CursorIcon::ResizeNwSe
            }
            Grip::Resize(..) => CursorIcon::ResizeNeSw,
        }
    }

    /// ボタンを押した。`rect` は、大きさ `size` の画像を出している所。
    /// `keep` なら、動かさずに離しても、今の範囲を残す（メニューを閉じるために押したとき）。
    pub fn press(&mut self, at: Pos2, rect: Rect, size: (u32, u32), clip: Rect, keep: bool) {
        self.drag = Some(Drag {
            grip: self.grip_at(at, rect, size, clip),
            from: to_image(at, rect, size),
            area: self.area,
            moved: false,
            keep,
        });
    }

    /// 押したまま `at` に動かした。`slack` は、動かしたとみなさない幅（論理ピクセル）。
    pub fn moved(
        &mut self,
        at: Pos2,
        rect: Rect,
        size: (u32, u32),
        slack: f32,
        settings: &SelectSettings,
    ) {
        let Some(drag) = &mut self.drag else { return };
        let to = to_image(at, rect, size);
        if !drag.moved {
            let scale = rect.width() / size.0 as f32;
            if (to - drag.from).length() * scale <= slack {
                return;
            }
            drag.moved = true;
        }
        let steps = settings.steps();
        let pixel = |v: f32, max: u32| (v.floor().max(0.0) as u32).min(max - 1);
        let delta = |from: f32, to: f32| to.floor() as i64 - from.floor() as i64;
        let along = |axis: usize| {
            let (from, to, max) = match axis {
                0 => (drag.from.x, to.x, size.0),
                _ => (drag.from.y, to.y, size.1),
            };
            let old = drag.area.map(|a| match axis {
                0 => (a.x, a.width),
                _ => (a.y, a.height),
            });
            let (start_step, size_step) = (steps.start[axis], steps.size[axis]);
            let resize = |edge: Edge, (start, len): (u32, u32)| {
                let end = start + len - 1;
                let shifted = |v: u32| {
                    let v = i64::from(v) + delta(from, to);
                    v.clamp(0, i64::from(max) - 1) as u32
                };
                match edge {
                    Edge::None => (start, len),
                    Edge::Min => span(end, shifted(start), start_step, size_step, max),
                    Edge::Max => span(start, shifted(end), start_step, size_step, max),
                }
            };
            match (drag.grip, old) {
                (Grip::Move, Some((start, len))) => {
                    let limit = i64::from(max - len);
                    let start = (i64::from(start) + delta(from, to)).clamp(0, limit) as u32;
                    (start / start_step * start_step, len)
                }
                (Grip::Resize(x, y), Some(old)) => resize(if axis == 0 { x } else { y }, old),
                _ => span(pixel(from, max), pixel(to, max), start_step, size_step, max),
            }
        };
        let ((x, width), (y, height)) = (along(0), along(1));
        self.area = Some(Area {
            x,
            y,
            width,
            height,
        });
    }

    /// ボタンを離した。範囲の外を、動かさずに押しただけなら、選択をやめる。
    pub fn release(&mut self) {
        if let Some(drag) = self.drag.take()
            && !drag.moved
            && !drag.keep
            && drag.grip == Grip::New
        {
            self.area = None;
        }
    }
}

/// 画面の場所を、画像の画素に直す（画像の外にもなる）。
pub fn to_image(at: Pos2, rect: Rect, size: (u32, u32)) -> Vec2 {
    (at - rect.min) * vec2(size.0 as f32, size.1 as f32) / rect.size()
}

/// 画面の場所にある画素。画像の外なら None。
pub fn pixel_at(at: Pos2, rect: Rect, size: (u32, u32)) -> Option<(u32, u32)> {
    let p = to_image(at, rect, size);
    let inside = p.x >= 0.0 && p.y >= 0.0 && p.x < size.0 as f32 && p.y < size.1 as f32;
    inside.then_some((p.x as u32, p.y as u32))
}

/// カーソルが表示領域の外に出たときの、画像をずらす速さ（1秒あたりの論理ピクセル）。
pub fn auto_scroll(at: Pos2, area: Rect) -> Vec2 {
    let over = at - at.clamp(area.min, area.max);
    -over * 12.0
}

/// 範囲の大きさを変えるためのハンドル。
struct Handle {
    rect: Rect,
    x: Edge,
    y: Edge,
}

/// 四隅と、各辺の真ん中のハンドル（つかむときに先に調べる順）。範囲の端が表示領域の端にあるときは、
/// 隠れないように内側へ寄せる。
fn handles(area: Rect, clip: Rect) -> Vec<Handle> {
    let place = |edge: Edge, min: f32, max: f32, clip_min: f32, clip_max: f32| {
        // 小さい範囲を隠さないよう、内側にかかる幅を狭くする。
        let inner = (HANDLE / 2.0).min((max - min) / 4.0);
        let on_screen = |v: f32| (clip_min - 0.5..=clip_max + 0.5).contains(&v);
        let start = match edge {
            Edge::Min if on_screen(min) => (min + inner - HANDLE).max(clip_min),
            Edge::Min => min + inner - HANDLE,
            Edge::Max if on_screen(max) => (max - inner).min(clip_max - HANDLE),
            Edge::Max => max - inner,
            Edge::None => (min + max - HANDLE) / 2.0,
        };
        (start, start + HANDLE)
    };
    use Edge::{Max, Min, None};
    let corners = [(Min, Min), (Max, Min), (Min, Max), (Max, Max)];
    let mut places = corners.to_vec();
    if area.width() >= HANDLE_ROOM {
        places.extend([(None, Min), (None, Max)]);
    }
    if area.height() >= HANDLE_ROOM {
        places.extend([(Min, None), (Max, None)]);
    }
    places
        .into_iter()
        .map(|(x, y)| {
            let (x0, x1) = place(x, area.min.x, area.max.x, clip.min.x, clip.max.x);
            let (y0, y1) = place(y, area.min.y, area.max.y, clip.min.y, clip.max.y);
            Handle {
                rect: Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)),
                x,
                y,
            }
        })
        .collect()
}

/// 範囲を囲む破線の太さと、白と黒それぞれの長さ（論理ピクセル）。画像の倍率では変わらない。
const FRAME_WIDTH: f32 = 2.0;
const FRAME_DASH: f32 = 6.0;

/// 範囲を囲む、白と黒の破線を描く。範囲の中の画素を隠さないよう、線は外側に置く。
/// 線の内側のふちが、範囲の端になる。
pub fn draw(painter: &egui::Painter, area: Rect) {
    let ppp = painter.ctx().pixels_per_point();
    let mut mesh = egui::Mesh::default();
    for (rect, white) in frame(area, painter.clip_rect(), ppp) {
        let color = match white {
            true => egui::Color32::WHITE,
            false => egui::Color32::BLACK,
        };
        // ふちをぼかさないよう、画面の画素にそろえた四角をそのまま塗る。
        mesh.add_colored_rect(rect, color);
    }
    // どんな色の上でも見えるよう、白い四角を黒でふちどる。
    let snap = |v: f32| (v * ppp).round() / ppp;
    let border = ppp.round().max(1.0) / ppp;
    for h in handles(area, painter.clip_rect()) {
        let min = pos2(snap(h.rect.min.x), snap(h.rect.min.y));
        let rect = Rect::from_min_size(min, Vec2::splat(snap(HANDLE)));
        mesh.add_colored_rect(rect, egui::Color32::BLACK);
        mesh.add_colored_rect(rect.shrink(border), egui::Color32::WHITE);
    }
    painter.add(mesh);
}

/// 破線の1つずつの四角と、それが白いかどうか。見える所だけを作る。
fn frame(area: Rect, clip: Rect, ppp: f32) -> Vec<(Rect, bool)> {
    let snap = |v: f32| (v * ppp).round() / ppp;
    let width = (FRAME_WIDTH * ppp).round().max(1.0) / ppp;
    let dash = (FRAME_DASH * ppp).round().max(1.0) / ppp;
    let (left, right) = (snap(area.min.x), snap(area.max.x));
    let (top, bottom) = (snap(area.min.y), snap(area.max.y));
    // 範囲が表示領域の端まであって、外側に線を置く所がなければ、その分だけ内側に置く。
    let before = |edge: f32, min: f32| match edge >= min - 0.5 / ppp {
        true => (edge - width).max(snap(min)),
        false => edge - width,
    };
    let after = |edge: f32, max: f32| match edge <= max + 0.5 / ppp {
        true => edge.min(snap(max) - width),
        false => edge,
    };
    let (x0, x1) = (before(left, clip.min.x), after(right, clip.max.x));
    let (y0, y1) = (before(top, clip.min.y), after(bottom, clip.max.y));

    let mut out = Vec::new();
    // 点の始まりは範囲の角にそろえたまま、見える所だけを作る。
    let mut line = |start: f32, end: f32, min: f32, max: f32, rect: &dyn Fn(f32, f32) -> Rect| {
        let mut i = ((min - start) / dash).floor().max(0.0);
        while start + i * dash < end.min(max) {
            let from = start + i * dash;
            let piece = rect(from, (from + dash).min(end));
            if piece.intersects(clip) {
                out.push((piece, i % 2.0 == 1.0));
            }
            i += 1.0;
        }
    };
    let (outer_right, outer_bottom) = (x1 + width, y1 + width);
    for y in [y0, y1] {
        line(x0, outer_right, clip.min.x, clip.max.x, &|a, b| {
            Rect::from_min_max(pos2(a, y), pos2(b, y + width))
        });
    }
    for x in [x0, x1] {
        line(y0, outer_bottom, clip.min.y, clip.max.y, &|a, b| {
            Rect::from_min_max(pos2(x, a), pos2(x + width, b))
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u32, u32) = (100, 60);

    /// 2倍で出しているときの画面の場所。
    fn at(x: f32, y: f32) -> Pos2 {
        pos2(10.0 + x * 2.0, 20.0 + y * 2.0)
    }

    fn rect() -> Rect {
        Rect::from_min_max(at(0.0, 0.0), at(100.0, 60.0))
    }

    fn drag(s: &mut Selection, unit: Unit, from: Pos2, to: Pos2) -> Option<[u32; 4]> {
        let settings = SelectSettings {
            unit,
            ..Default::default()
        };
        s.press(from, rect(), SIZE, rect(), false);
        s.moved(to, rect(), SIZE, 3.0, &settings);
        s.release();
        s.area().map(|a| [a.x, a.y, a.width, a.height])
    }

    #[test]
    fn selecting_moving_and_resizing() {
        let mut s = Selection::default();
        let free = Unit::Free;
        // 逆向きに動かしても、両方の画素が入る。
        assert_eq!(
            drag(&mut s, free, at(40.5, 30.5), at(20.5, 10.5)),
            Some([20, 10, 21, 21])
        );
        // 動かすと、画像の端で止まる。
        assert_eq!(
            drag(&mut s, free, at(30.5, 20.5), at(35.5, 90.5)),
            Some([25, 39, 21, 21])
        );
        // 右の端だけを動かす。
        assert_eq!(
            drag(&mut s, free, at(45.9, 50.0), at(55.9, 10.0)),
            Some([25, 39, 31, 21])
        );
        // 左上のかどを、右下の端を越えて動かす。
        assert_eq!(
            drag(&mut s, free, at(25.1, 39.1), at(65.1, 49.1)),
            Some([55, 49, 11, 11])
        );
        // 画像の外まで動かす。
        assert_eq!(
            drag(&mut s, free, at(5.0, 5.0), at(-50.0, 500.0)),
            Some([0, 5, 6, 55])
        );
        // 範囲の外を押しただけなら、選択をやめる。中なら残す。
        assert!(drag(&mut s, free, at(2.0, 30.0), at(2.0, 30.0)).is_some());
        assert_eq!(drag(&mut s, free, at(80.0, 10.0), at(80.5, 10.0)), None);
    }

    #[test]
    fn handles_change_the_size() {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0));
        let mut s = Selection::default();
        let area = Area {
            x: 20,
            y: 10,
            width: 40,
            height: 30,
        };
        s.set(Some(area));
        let r = area.on_screen(rect(), SIZE);
        let all = handles(r, clip);
        assert_eq!(all.len(), 8);
        for h in &all {
            // 真ん中でも、見た目より少し外側でも、同じ所をつかめる。
            let out = h.rect.center() - r.center();
            let out = h.rect.center() + vec2(out.x.signum(), out.y.signum()) * 7.0;
            let out = pos2(
                if h.x == Edge::None {
                    h.rect.center().x
                } else {
                    out.x
                },
                if h.y == Edge::None {
                    h.rect.center().y
                } else {
                    out.y
                },
            );
            for at in [h.rect.center(), out] {
                assert_eq!(s.grip_at(at, rect(), SIZE, clip), Grip::Resize(h.x, h.y));
            }
        }
        assert_eq!(s.grip_at(r.center(), rect(), SIZE, clip), Grip::Move);
        // ハンドルの間の、辺のどこでもつかめる。
        let edge = pos2(r.min.x + 20.0, r.min.y);
        let top = Grip::Resize(Edge::None, Edge::Min);
        assert_eq!(s.grip_at(edge, rect(), SIZE, clip), top);
        // 左上のかどを、右の端だけを越えて動かすと、カーソルの向きが変わる。
        let from = r.min;
        assert_eq!(s.cursor(from, rect(), SIZE, clip), CursorIcon::ResizeNwSe);
        s.press(from, rect(), SIZE, clip, false);
        let to = at(80.5, 12.5);
        s.moved(to, rect(), SIZE, 3.0, &SelectSettings::default());
        assert_eq!(s.cursor(to, rect(), SIZE, clip), CursorIcon::ResizeNeSw);
    }

    #[test]
    fn handles_leave_room_and_stay_visible() {
        let mut s = Selection::default();
        for (width, height) in [(1, 1), (4, 3), (8, 40)] {
            let area = Area {
                x: 30,
                y: 10,
                width,
                height,
            };
            s.set(Some(area));
            let r = area.on_screen(rect(), SIZE);
            // 小さい範囲でも、中をつかんで動かせ、かどもつかめる。
            assert_eq!(s.grip_at(r.center(), rect(), SIZE, rect()), Grip::Move);
            let corner = Grip::Resize(Edge::Max, Edge::Max);
            let at = r.max + Vec2::splat(5.0);
            assert_eq!(s.grip_at(at, rect(), SIZE, rect()), corner);
            let shown = handles(r, rect());
            for (i, a) in shown.iter().enumerate() {
                for b in &shown[i + 1..] {
                    assert!(!a.rect.shrink(0.01).intersects(b.rect), "{width}×{height}");
                }
            }
        }
        // 表示領域いっぱいの範囲でも、8か所とも見える。
        let shown = handles(rect(), rect());
        assert_eq!(shown.len(), 8);
        assert!(shown.iter().all(|h| rect().contains_rect(h.rect)));
    }

    #[test]
    fn units_are_kept() {
        let mut s = Selection::default();
        let unit = Unit::Square(16);
        assert_eq!(
            drag(&mut s, unit, at(20.0, 20.0), at(33.0, 21.0)),
            Some([16, 16, 32, 16])
        );
        assert_eq!(
            drag(&mut s, unit, at(30.0, 24.0), at(39.0, 24.0)),
            Some([16, 16, 32, 16]),
            "次のますまで届いていない"
        );
        assert_eq!(
            drag(&mut s, unit, at(30.0, 24.0), at(47.0, 24.0)),
            Some([32, 16, 32, 16])
        );
        // 端の半端なところ：入る分だけ。1ますも入らなければ、端まで。
        assert_eq!(span(50, 99, 16, 16, 100), (48, 48));
        assert_eq!(span(98, 99, 16, 16, 100), (96, 4));
        assert_eq!(span(3, 4, 1, 8, 100), (3, 8));
    }

    #[test]
    fn areas_inside_the_image() {
        let area = Area::full(100, 60);
        assert!(area.fits(SIZE) && !area.fits((99, 60)));
        assert_eq!(area.last(), (99, 59));
        assert!(!Area { x: 101, ..area }.fits(SIZE));
        assert_eq!(area.on_screen(rect(), SIZE), rect());
        assert_eq!(pixel_at(at(99.9, 0.1), rect(), SIZE), Some((99, 0)));
        assert_eq!(pixel_at(at(100.1, 0.1), rect(), SIZE), None);
    }

    #[test]
    fn frame_stays_outside_the_area() {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
        let area = Rect::from_min_max(pos2(100.0, 120.0), pos2(300.0, 220.0));
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            let pieces = frame(area, clip, ppp);
            let half = 0.5 / ppp;
            // 範囲の中（端から画面の半画素より内側）には、線がかからない。
            assert!(
                pieces
                    .iter()
                    .all(|(r, _)| !r.intersects(area.shrink(half + 0.01)))
            );
            // 白と黒が、だいたい同じ数だけある。
            let white = pieces.iter().filter(|(_, white)| *white).count();
            assert!(white.abs_diff(pieces.len() - white) <= 4);
        }
    }

    #[test]
    fn frame_is_visible_at_the_edges_and_small_when_huge() {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
        // 表示領域いっぱいの範囲でも、4辺とも見える所にある。
        let pieces = frame(clip, clip, 1.5);
        assert!(
            pieces
                .iter()
                .all(|(r, _)| clip.expand(0.01).contains_rect(*r))
        );
        // とても大きく拡大しても、見える所の分しか作らない。
        let huge = Rect::from_min_max(pos2(-1.0e6, 10.0), pos2(1.0e6, 1.0e6));
        assert!(frame(huge, clip, 1.5).len() < 200);
    }

    #[test]
    fn closing_a_menu_keeps_the_area() {
        let mut s = Selection::default();
        drag(&mut s, Unit::Free, at(10.5, 10.5), at(20.5, 20.5));
        // メニューを閉じるために外を押しただけなら、範囲は残る。
        s.press(at(80.0, 50.0), rect(), SIZE, rect(), true);
        s.release();
        assert!(s.area().is_some());
        s.press(at(80.0, 50.0), rect(), SIZE, rect(), false);
        s.release();
        assert!(s.area().is_none());
    }
}
