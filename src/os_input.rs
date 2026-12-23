//! winit や egui では見分けられない入力を、OS から直接受け取る（シート No.173・No.177）。
//!
//! - テンキーの数字（NumLock がオンのとき）。egui では、上に並んだ数字キーと同じに見える。
//! - ウィンドウの枠の上での X1・X2 ボタン（Windows だけ）。

use egui::{Key, Modifiers};

use crate::keymap::Button;

#[cfg(windows)]
pub use win::{install, set_context, set_enabled, take};

/// OS から直接受け取った入力。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum OsInput {
    Key(Button),
    /// ウィンドウの枠の上での X1・X2（シート No.177：固定で前・次のファイル）。
    FramePrev,
    FrameNext,
}

#[cfg(windows)]
mod win {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock, PoisonError};

    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DECIMAL, VK_NUMPAD0, VK_NUMPAD9};
    use windows::Win32::UI::WindowsAndMessaging::{MSG, WM_KEYDOWN, WM_NCXBUTTONUP};
    use winit::platform::windows::EventLoopBuilderExtWindows;

    use super::{Button, OsInput};

    static QUEUE: Mutex<Vec<OsInput>> = Mutex::new(Vec::new());
    static ENABLED: AtomicBool = AtomicBool::new(true);
    static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

    /// ウィンドウへのメッセージを、winit より先に見る。
    pub fn install(options: &mut eframe::NativeOptions) {
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_msg_hook(|msg| {
                // SAFETY: winit が、呼び出しの間だけ有効な MSG を渡す。
                let msg = unsafe { &*msg.cast::<MSG>() };
                let input = match msg.message {
                    WM_KEYDOWN if ENABLED.load(Ordering::Relaxed) => numpad(msg.wParam.0),
                    WM_NCXBUTTONUP => match msg.wParam.0 >> 16 & 0xffff {
                        1 => Some(OsInput::FramePrev),
                        2 => Some(OsInput::FrameNext),
                        _ => None,
                    },
                    _ => None,
                };
                let Some(input) = input else { return false };
                let mut queue = QUEUE.lock().unwrap_or_else(PoisonError::into_inner);
                queue.push(input);
                if let Some(ctx) = CONTEXT.get() {
                    ctx.request_repaint();
                }
                true // 受け取ったので、winit には渡さない。
            });
        }));
    }

    fn numpad(key: usize) -> Option<OsInput> {
        let (first, last) = (usize::from(VK_NUMPAD0.0), usize::from(VK_NUMPAD9.0));
        let button = if (first..=last).contains(&key) {
            Button::Numpad((key - first) as u8)
        } else if key == usize::from(VK_DECIMAL.0) {
            Button::NumpadDecimal
        } else {
            return None;
        };
        Some(OsInput::Key(button))
    }

    /// 受け取ったときに描き直す画面を決める。
    pub fn set_context(ctx: &egui::Context) {
        let _ = CONTEXT.set(ctx.clone());
    }

    /// テンキーを受け取るか。文字を入力している間は、普通の数字として届くようにする。
    pub fn set_enabled(enabled: bool) {
        ENABLED.store(enabled, Ordering::Relaxed);
    }

    /// たまっている入力を取り出す。
    pub fn take() -> Vec<OsInput> {
        std::mem::take(&mut QUEUE.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(not(windows))]
pub fn install(_options: &mut eframe::NativeOptions) {}
#[cfg(not(windows))]
pub fn set_context(_ctx: &egui::Context) {}
#[cfg(not(windows))]
pub fn set_enabled(_enabled: bool) {}
#[cfg(not(windows))]
pub fn take() -> Vec<OsInput> {
    Vec::new()
}

/// 文字の入力欄などでの、切り取り・コピー・貼り付け。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clipboard {
    Cut,
    Copy,
    Paste,
}

/// 切り取り・コピー・貼り付けのキーか。egui-winit の決め方に合わせてある。
/// Shift+Delete などの古くからの組み合わせは、Windows だけ（`windows`）。
pub fn clipboard(key: Key, m: Modifiers, windows: bool) -> Option<Clipboard> {
    match key {
        Key::Cut => Some(Clipboard::Cut),
        Key::Copy => Some(Clipboard::Copy),
        Key::Paste => Some(Clipboard::Paste),
        Key::X if m.command_only() => Some(Clipboard::Cut),
        Key::C if m.command_only() => Some(Clipboard::Copy),
        Key::V if m.command_only() => Some(Clipboard::Paste),
        Key::Delete if windows && m.shift => Some(Clipboard::Cut),
        Key::Insert if windows && m.ctrl => Some(Clipboard::Copy),
        Key::Insert if windows && m.shift => Some(Clipboard::Paste),
        _ => None,
    }
}

/// 届いたキーが、テンキーで押されたものならテンキーにする。
pub fn button(key: Key) -> Button {
    let numpad = match key {
        Key::Num0 => Button::Numpad(0),
        Key::Num1 => Button::Numpad(1),
        Key::Num2 => Button::Numpad(2),
        Key::Num3 => Button::Numpad(3),
        Key::Num4 => Button::Numpad(4),
        Key::Num5 => Button::Numpad(5),
        Key::Num6 => Button::Numpad(6),
        Key::Num7 => Button::Numpad(7),
        Key::Num8 => Button::Numpad(8),
        Key::Num9 => Button::Numpad(9),
        Key::Period => Button::NumpadDecimal,
        _ => return Button::Key(key),
    };
    if is_numpad_down(numpad) {
        numpad
    } else {
        Button::Key(key)
    }
}

/// X11：テンキーのそのキーが、今押されているかを X サーバーに尋ねる。
/// Wayland には尋ねる方法が無いので、普通の数字キーとして扱う。
#[cfg(target_os = "linux")]
fn is_numpad_down(button: Button) -> bool {
    use x11rb::protocol::xproto::ConnectionExt;
    use x11rb::rust_connection::RustConnection;
    thread_local! {
        static CONNECTION: Option<RustConnection> = x11rb::connect(None).ok().map(|(c, _)| c);
    }
    // evdev のキー番号（X11 では 8 を足したもの）。
    let code = match button {
        Button::Numpad(n) => [90, 87, 88, 89, 83, 84, 85, 79, 80, 81][usize::from(n)],
        Button::NumpadDecimal => 91,
        Button::Key(_) => return false,
    };
    CONNECTION.with(|c| {
        c.as_ref()
            .and_then(|c| c.query_keymap().ok()?.reply().ok())
            .is_some_and(|r| r.keys[code / 8] >> (code % 8) & 1 == 1)
    })
}

/// Windows では `take` で受け取るので、ここには届かない。
#[cfg(not(target_os = "linux"))]
fn is_numpad_down(_button: Button) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_keys() {
        let (ctrl, shift) = (Modifiers::CTRL | Modifiers::COMMAND, Modifiers::SHIFT);
        for windows in [false, true] {
            assert_eq!(clipboard(Key::X, ctrl, windows), Some(Clipboard::Cut));
            assert_eq!(clipboard(Key::C, ctrl, windows), Some(Clipboard::Copy));
            assert_eq!(clipboard(Key::V, ctrl, windows), Some(Clipboard::Paste));
            assert_eq!(clipboard(Key::C, ctrl | shift, windows), None);
            assert_eq!(clipboard(Key::Delete, Modifiers::NONE, windows), None);
            let old = |c| windows.then_some(c);
            assert_eq!(clipboard(Key::Delete, shift, windows), old(Clipboard::Cut));
            assert_eq!(clipboard(Key::Insert, ctrl, windows), old(Clipboard::Copy));
            assert_eq!(
                clipboard(Key::Insert, shift, windows),
                old(Clipboard::Paste)
            );
        }
    }
}
