//! 左右の矢印のカーソルが出ている所のドラッグは、左右の動きだけを効かせる。
//!
//! egui の数値の欄は、上下に動かしても値が変わる。欄はスライダーや色を選ぶ小窓の中にもあり、
//! 個別には変えられないので、egui に渡す前のマウスの動きから、上下の分を除く。

use egui::{Context, CursorIcon, Event, FullOutput, RawInput};

/// `Context::add_plugin` に渡す。
#[derive(Default)]
pub struct Sideways {
    /// 前のフレームのカーソル。
    cursor: CursorIcon,
    /// ボタンを押した高さ。押していなければ None。
    pressed_y: Option<f32>,
}

impl egui::Plugin for Sideways {
    fn debug_name(&self) -> &'static str {
        "sideways"
    }

    fn input_hook(&mut self, _ctx: &Context, input: &mut RawInput) {
        let sideways = matches!(
            self.cursor,
            CursorIcon::ResizeHorizontal | CursorIcon::ResizeEast | CursorIcon::ResizeWest
        );
        let mut events = Vec::with_capacity(input.events.len());
        for event in input.events.drain(..) {
            match event {
                Event::PointerButton { pos, pressed, .. } => {
                    self.pressed_y = pressed.then_some(pos.y);
                }
                Event::PointerMoved(pos) if sideways => {
                    if let Some(y) = self.pressed_y {
                        // 本当の位置も先に渡す。egui はそれを見て、上下に動かしただけのときも、
                        // クリック（値の入力を始める）ではなくドラッグとして扱う。
                        events.push(event);
                        events.push(Event::PointerMoved(egui::pos2(pos.x, y)));
                        continue;
                    }
                }
                _ => {}
            }
            events.push(event);
        }
        input.events = events;
    }

    fn output_hook(&mut self, _ctx: &Context, output: &mut FullOutput) {
        self.cursor = output.platform_output.cursor_icon;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{DragValue, Pos2, Rect, Slider, Vec2, vec2};

    /// 数値の欄の中央から `by` だけドラッグしたあとの値と、値の入力が始まったかどうか。
    fn drag(slider: bool, by: Vec2) -> (f64, bool) {
        let ctx = Context::default();
        ctx.add_plugin(Sideways::default());
        let mut value = 50.0;
        let mut field = Rect::NOTHING;
        let mut step = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                ui.add_space(150.0);
                let r = match slider {
                    true => ui.add(Slider::new(&mut value, 0.0..=100.0).step_by(1.0)),
                    false => ui.add(DragValue::new(&mut value).range(0.0..=100.0)),
                };
                field = r.rect;
            });
            output.textures_delta.clear();
            field
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        step(Vec::new());
        // スライダーの数値の欄は、右の端にある。
        let from = step(Vec::new()).right_center() - vec2(15.0, 0.0);
        step(vec![Event::PointerMoved(from)]);
        step(vec![button(from, true)]);
        // 1回で 6 画素より多く動かし、左右だけでも斜めでも、1回目からドラッグになるようにする。
        for i in 1..=4 {
            let pos = from + by * (i as f32 / 4.0);
            step(vec![Event::PointerMoved(pos)]);
        }
        step(vec![button(from + by, false)]);
        step(Vec::new());
        (value, ctx.memory(|m| m.focused().is_some()))
    }

    #[test]
    fn only_sideways_movement_changes_a_number() {
        for slider in [false, true] {
            for y in [-80.0, 80.0] {
                assert_eq!(drag(slider, vec2(0.0, y)), (50.0, false), "{slider} {y}");
            }
            for x in [-40.0, 40.0] {
                let (straight, _) = drag(slider, vec2(x, 0.0));
                assert_eq!(straight > 50.0, x > 0.0, "{slider} {x}");
                assert_ne!(straight, 50.0, "{slider} {x}");
                for y in [-80.0, 80.0] {
                    let slanted = drag(slider, vec2(x, y));
                    assert_eq!(slanted, (straight, false), "{slider} {x} {y}");
                }
            }
            // 動かさずに離したときは、これまでどおり値を入力できる。
            assert_eq!(drag(slider, Vec2::ZERO), (50.0, true), "{slider}");
        }
    }
}
