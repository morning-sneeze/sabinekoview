//! マウスの割り当て（シート No.162〜No.167、No.175〜No.177）。既定は MassiGra 0.45 に合わせる。

use std::collections::BTreeMap;

use egui::{PointerButton, Pos2, Vec2};

use crate::command::{self, Action};

/// 設定ファイルに書く、直した割り当て：操作の名前と、機能の名前（無しは空）。
pub type MouseSettings = BTreeMap<String, String>;

/// 2回目のクリックをダブルクリックとみなす、間隔（秒）と距離（論理ピクセル）。
const DOUBLE_CLICK_SECONDS: f64 = 0.4;
const DOUBLE_CLICK_DISTANCE: f32 = 6.0;

pub const BUTTONS: [PointerButton; 5] = [
    PointerButton::Primary,
    PointerButton::Secondary,
    PointerButton::Middle,
    PointerButton::Extra1,
    PointerButton::Extra2,
];

/// 設定ファイルと翻訳ファイルで使う、ボタンの名前。
pub fn button_name(b: PointerButton) -> &'static str {
    match b {
        PointerButton::Primary => "left",
        PointerButton::Secondary => "right",
        PointerButton::Middle => "middle",
        PointerButton::Extra1 => "x1",
        PointerButton::Extra2 => "x2",
    }
}

/// ドラッグのほかの操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Click(PointerButton),
    DoubleClick(PointerButton),
    WheelUp,
    WheelDown,
}

impl Trigger {
    /// 割り当ての画面に並べる順。
    pub fn all() -> impl Iterator<Item = Trigger> {
        let clicks = |b| [Trigger::Click(b), Trigger::DoubleClick(b)];
        BUTTONS
            .into_iter()
            .flat_map(clicks)
            .chain([Trigger::WheelUp, Trigger::WheelDown])
    }

    /// 設定ファイルの書き方。`held` は、押しながらのボタン。
    pub fn id(self, held: Option<PointerButton>) -> String {
        let name = match self {
            Trigger::Click(b) => button_name(b).to_owned(),
            Trigger::DoubleClick(b) => format!("{}_double", button_name(b)),
            Trigger::WheelUp => "wheel_up".to_owned(),
            Trigger::WheelDown => "wheel_down".to_owned(),
        };
        match held {
            Some(h) => format!("{}+{name}", button_name(h)),
            None => name,
        }
    }

    /// このボタンを押しながらの操作として、使えるか。
    pub fn works_with(self, held: PointerButton) -> bool {
        !matches!(self, Trigger::Click(b) | Trigger::DoubleClick(b) if b == held)
    }
}

/// ドラッグの機能。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drag {
    Scroll,
    Zoom,
    /// ウィンドウの移動。OS の機能を使うので、左ボタンだけ。
    MoveWindow,
}

impl Drag {
    pub const ALL: [Drag; 3] = [Drag::Scroll, Drag::Zoom, Drag::MoveWindow];

    pub fn id(self) -> &'static str {
        match self {
            Drag::Scroll => "scroll",
            Drag::Zoom => "zoom",
            Drag::MoveWindow => "move_window",
        }
    }

    pub fn works_with(self, b: PointerButton) -> bool {
        self != Drag::MoveWindow || b == PointerButton::Primary
    }
}

/// 設定ファイルの書き方。
pub fn drag_id(b: PointerButton) -> String {
    format!("drag_{}", button_name(b))
}

/// 既定の割り当て。無ければ空。
pub fn default_of(id: &str) -> &'static str {
    match id {
        "left_double" => "fullscreen",
        "right" => "popup_root",
        "middle" | "middle_double" => "exit",
        "x2" | "x2_double" => "original_or_fit",
        "wheel_up" => "prev",
        "wheel_down" => "next",
        "left+wheel_up" => "scroll_up_wheel",
        "left+wheel_down" => "scroll_down_wheel",
        "right+wheel_up" => "scroll_left_wheel",
        "right+wheel_down" => "scroll_right_wheel",
        "drag_left" => "scroll",
        "drag_x1" => "zoom",
        _ => "",
    }
}

/// 今の割り当て。
pub fn get<'a>(settings: &'a MouseSettings, id: &str) -> &'a str {
    settings.get(id).map_or(default_of(id), String::as_str)
}

/// 割り当てを変える。既定と同じなら、設定から消す。
pub fn set(settings: &mut MouseSettings, id: &str, value: &str) {
    if value == default_of(id) {
        settings.remove(id);
    } else {
        settings.insert(id.to_owned(), value.to_owned());
    }
}

/// 操作から機能を引く表。
pub struct MouseMap {
    actions: Vec<(Option<PointerButton>, Trigger, Action)>,
    drags: Vec<(PointerButton, Drag)>,
}

impl MouseMap {
    pub fn new(settings: &MouseSettings) -> Self {
        let mut actions = Vec::new();
        for held in std::iter::once(None).chain(BUTTONS.map(Some)) {
            for t in Trigger::all().filter(|t| held.is_none_or(|h| t.works_with(h))) {
                if let Some(c) = command::by_id(get(settings, &t.id(held))) {
                    actions.push((held, t, c.action));
                }
            }
        }
        let drag = |b: PointerButton| {
            let id = get(settings, &drag_id(b)).to_owned();
            let drag = Drag::ALL.into_iter().find(|d| d.id() == id)?;
            drag.works_with(b).then_some((b, drag))
        };
        Self {
            actions,
            drags: BUTTONS.into_iter().filter_map(drag).collect(),
        }
    }

    fn action(&self, held: Option<PointerButton>, trigger: Trigger) -> Option<Action> {
        let found = |(h, t, _): &&(_, _, _)| (*h, *t) == (held, trigger);
        self.actions.iter().find(found).map(|(_, _, a)| *a)
    }

    fn drag(&self, button: PointerButton) -> Option<Drag> {
        let found = self.drags.iter().find(|(b, _)| *b == button);
        found.map(|(_, d)| *d)
    }
}

/// 操作の結果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Output {
    Action(Action),
    /// ドラッグで動いた量と、押し始めた位置。
    Drag(Drag, Vec2, Pos2),
    DragEnd,
}

/// 押しているボタン。
#[derive(Debug, Clone, Copy)]
struct Pressed {
    button: PointerButton,
    /// 押し始めた位置。
    origin: Pos2,
    /// 動いた量を数える基準（ドラッグの間は、前の位置）。
    pos: Pos2,
    /// ほかの操作に使ったので、離してもクリックにしない。
    used: bool,
    dragging: bool,
}

/// 画像の上でのマウスの状態。egui のクリックは、押しながらの操作を見分けないので、自前で判定する。
#[derive(Debug, Default)]
pub struct Mouse {
    pressed: Vec<Pressed>,
    /// 前のクリック（ダブルクリックを見分けるため）。
    last_click: Option<(PointerButton, Option<PointerButton>, Pos2, f64)>,
}

impl Mouse {
    /// ボタンを押した。`ignore` なら、離してもクリックにしない。
    pub fn press(&mut self, button: PointerButton, pos: Pos2, ignore: bool) {
        self.pressed.retain(|p| p.button != button);
        self.pressed.push(Pressed {
            button,
            origin: pos,
            pos,
            used: ignore,
            dragging: false,
        });
    }

    /// 最初に押したボタン（`except` のほか）。
    fn held(&mut self, except: Option<PointerButton>) -> Option<&mut Pressed> {
        self.pressed.iter_mut().find(|p| Some(p.button) != except)
    }

    /// ボタンを離した。
    pub fn release(
        &mut self,
        button: PointerButton,
        pos: Pos2,
        now: f64,
        map: &MouseMap,
    ) -> Option<Output> {
        let i = self.pressed.iter().position(|p| p.button == button)?;
        let p = self.pressed.remove(i);
        if p.dragging {
            return Some(Output::DragEnd);
        }
        if p.used {
            return None;
        }
        let held = self.held(None).map(|h| {
            h.used = true;
            h.button
        });
        let double = self.last_click.take().is_some_and(|(b, h, at, time)| {
            (b, h) == (button, held)
                && now - time <= DOUBLE_CLICK_SECONDS
                && at.distance(pos) <= DOUBLE_CLICK_DISTANCE
        });
        // 3回目からは、また1回目として数える。
        self.last_click = (!double).then_some((button, held, pos, now));
        let action = |t| map.action(held, t);
        // ダブルクリックに何も無ければ、2回のクリックとして扱う。
        let action = double
            .then(|| action(Trigger::DoubleClick(button)))
            .flatten()
            .or_else(|| action(Trigger::Click(button)));
        action.map(Output::Action)
    }

    /// カーソルが動いた。`slack` は、ドラッグとみなすまでの余裕。
    pub fn moved(&mut self, pos: Pos2, slack: f32, map: &MouseMap) -> Option<Output> {
        let dragging = self.pressed.iter().any(|p| p.dragging);
        for p in &mut self.pressed {
            let Some(drag) = map.drag(p.button) else {
                continue;
            };
            let delta = pos - p.pos;
            if !p.dragging && (dragging || delta.length() <= slack) {
                continue;
            }
            p.dragging = true;
            p.pos = pos;
            let from = p.origin;
            if drag == Drag::MoveWindow {
                // ここからは OS が動かし、ボタンを離したことも届かない。
                self.pressed.clear();
            }
            return Some(Output::Drag(drag, delta, from));
        }
        None
    }

    /// ホイールを1段回した。
    pub fn wheel(&mut self, up: bool, map: &MouseMap) -> Option<Output> {
        let held = self.held(None).map(|h| {
            h.used = true;
            h.button
        });
        let t = if up {
            Trigger::WheelUp
        } else {
            Trigger::WheelDown
        };
        map.action(held, t).map(Output::Action)
    }

    /// 押しているボタンを、すべて使ったことにして忘れる（タッチのジェスチャーに替わったとき）。
    pub fn cancel(&mut self) {
        self.pressed.clear();
        self.last_click = None;
    }

    pub fn is_pressed(&self) -> bool {
        !self.pressed.is_empty()
    }

    /// 離したことが届かなかったボタンを忘れる（ウィンドウの外で離したときなど）。
    pub fn keep_down(&mut self, is_down: impl Fn(PointerButton) -> bool) -> bool {
        let was_dragging = self.pressed.iter().any(|p| p.dragging);
        self.pressed.retain(|p| is_down(p.button));
        was_dragging && !self.pressed.iter().any(|p| p.dragging)
    }
}

#[cfg(test)]
mod tests {
    use egui::{PointerButton::*, pos2, vec2};

    use super::*;
    use crate::command::{Menu, ScrollAmount, ScrollDir};

    const P: Pos2 = pos2(10.0, 10.0);

    fn click(m: &mut Mouse, map: &MouseMap, b: PointerButton, now: f64) -> Option<Output> {
        m.press(b, P, false);
        m.release(b, P, now, map)
    }

    #[test]
    fn default_ids_exist() {
        for held in std::iter::once(None).chain(BUTTONS.map(Some)) {
            for t in Trigger::all() {
                let id = default_of(&t.id(held));
                assert!(id.is_empty() || command::by_id(id).is_some(), "{id}");
            }
        }
        assert_eq!(MouseMap::new(&MouseSettings::new()).drags.len(), 2);
    }

    #[test]
    fn clicks_and_double_clicks() {
        let map = MouseMap::new(&MouseSettings::new());
        let mut m = Mouse::default();
        assert_eq!(click(&mut m, &map, Primary, 0.0), None);
        let full = Some(Output::Action(Action::ToggleFullscreen));
        assert_eq!(click(&mut m, &map, Primary, 0.1), full);
        assert_eq!(click(&mut m, &map, Primary, 0.2), None);
        assert_eq!(click(&mut m, &map, Primary, 2.0), None);
        let menu = Some(Output::Action(Action::Popup(Menu::Root)));
        assert_eq!(click(&mut m, &map, Secondary, 2.1), menu);
    }

    #[test]
    fn wheel_while_holding_does_not_click() {
        let map = MouseMap::new(&MouseSettings::new());
        let mut m = Mouse::default();
        assert_eq!(m.wheel(true, &map), Some(Output::Action(Action::Prev)));
        m.press(Secondary, P, false);
        let scroll = Action::Scroll(ScrollDir::Right, ScrollAmount::Wheel);
        assert_eq!(m.wheel(false, &map), Some(Output::Action(scroll)));
        assert_eq!(m.release(Secondary, P, 0.0, &map), None);
    }

    #[test]
    fn small_moves_are_still_clicks() {
        let map = MouseMap::new(&MouseSettings::new());
        let mut m = Mouse::default();
        m.press(Primary, P, false);
        assert_eq!(m.moved(P + vec2(2.0, 0.0), 4.0, &map), None);
        let from = P;
        let d = vec2(9.0, 0.0);
        assert_eq!(
            m.moved(P + d, 4.0, &map),
            Some(Output::Drag(Drag::Scroll, d, from))
        );
        assert_eq!(m.release(Primary, P + d, 0.0, &map), Some(Output::DragEnd));
        // ドラッグの機能が無いボタンは、動いてもクリックになる。
        m.press(Secondary, P, false);
        assert_eq!(m.moved(P + d, 4.0, &map), None);
        assert!(m.release(Secondary, P + d, 1.0, &map).is_some());
    }

    #[test]
    fn click_while_holding_another_button() {
        let mut s = MouseSettings::new();
        set(&mut s, "right+left", "jump");
        set(&mut s, "wheel_up", "");
        let map = MouseMap::new(&s);
        let mut m = Mouse::default();
        m.press(Secondary, P, false);
        let jump = Some(Output::Action(Action::ShowJump));
        assert_eq!(click(&mut m, &map, Primary, 0.0), jump);
        assert_eq!(m.release(Secondary, P, 0.1, &map), None);
        assert_eq!(m.wheel(true, &map), None);
        set(&mut s, "wheel_up", "prev");
        assert!(!s.contains_key("wheel_up"));
    }
}
