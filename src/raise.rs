//! 最小化していれば元に戻して、ウィンドウを手前に出す。

use egui::ViewportCommand;

pub fn to_front(ctx: &egui::Context, frame: &eframe::Frame) {
    #[cfg(target_os = "linux")]
    if x11(frame).is_some() {
        return;
    }
    let _ = frame;
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
}

/// X11 では、winit の頼み方だと断るウィンドウマネージャーがあり、ほかのウィンドウの上にも出ない。
/// ユーザーの操作によるものだと伝えて、ウィンドウマネージャーに頼む。
#[cfg(target_os = "linux")]
fn x11(frame: &eframe::Frame) -> Option<()> {
    use eframe::egui_wgpu::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask};

    let window = match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok()?,
        RawWindowHandle::Xcb(h) => h.window.get(),
        _ => return None,
    };
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let atom = conn.intern_atom(false, b"_NET_ACTIVE_WINDOW").ok()?;
    /// 送り主の種類：ユーザーの操作を受けたもの。
    const FROM_USER: u32 = 2;
    let message = ClientMessageEvent::new(
        32,
        window,
        atom.reply().ok()?.atom,
        [FROM_USER, x11rb::CURRENT_TIME, 0, 0, 0],
    );
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    conn.send_event(false, root, mask, message)
        .ok()?
        .check()
        .ok()
}
