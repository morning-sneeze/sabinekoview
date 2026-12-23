//! OS の知らせの音。

/// 音を1回鳴らす。鳴らせない環境では何もしない。
pub fn beep() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Diagnostics::Debug::MessageBeep;
        use windows::Win32::UI::WindowsAndMessaging::MB_OK;
        // SAFETY: 引数は決まった値だけ。すぐ戻る（音は OS が裏で鳴らす）。
        let _ = unsafe { MessageBeep(MB_OK) };
    }
    // X11（Wayland では XWayland）のベル。接続に少しかかるので、裏で行う。
    #[cfg(target_os = "linux")]
    std::thread::spawn(|| {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::ConnectionExt;
        if let Ok((x, _)) = x11rb::connect(None) {
            let _ = x.bell(0);
            let _ = x.flush();
        }
    });
}
