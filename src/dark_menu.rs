//! タイトルバーの右クリックなどで OS が出すメニューも、Windows がダークモードで、暗い配色なら暗くする。
//!
//! 公式の口がないので、uxtheme.dll の名前のない関数（番号で呼ぶ）を使う。winit も同じ組の関数を
//! 使っている。見つからなければ何もしないので、そのときはメニューが明るいまま出るだけになる。

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::core::{PCSTR, w};

/// この関数の組が入った最初の版（Windows 10 1809）。これより古いと、同じ番号が別の関数かもしれない。
const FIRST_BUILD: u32 = 17763;
/// SetPreferredAppMode（1809 では AllowDarkModeForApp。どちらも 1 で「OS に合わせて暗くする」）。
const SET_PREFERRED_APP_MODE: usize = 135;
/// FlushMenuThemes。すでに読んだメニューの見た目を捨てて、読み直させる。
const FLUSH_MENU_THEMES: usize = 136;
/// 暗くするのを許す。強制（2）にすると、ライトモードの Windows でファイルを選ぶ画面などに影響しうる。
const ALLOW_DARK: i32 = 1;
/// 何もしていないときの値。メニューは明るくなる。
const DEFAULT: i32 = 0;

/// メニューを、`dark` なら OS に合わせて暗く、そうでなければ明るくする。できたら true。
pub fn set(dark: bool) -> bool {
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: 版の番号を受け取るだけ。関数の型は、広く知られているものに合わせている。
    // uxtheme.dll は、終わるまで外さない。
    unsafe {
        if RtlGetVersion(&mut version).is_err() || version.dwBuildNumber < FIRST_BUILD {
            return false;
        }
        let dll = w!("uxtheme.dll");
        let Ok(module) = LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32) else {
            return false;
        };
        let find = |number: usize| GetProcAddress(module, PCSTR(number as *const u8));
        let (Some(set), Some(flush)) = (find(SET_PREFERRED_APP_MODE), find(FLUSH_MENU_THEMES))
        else {
            return false;
        };
        let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        set(if dark { ALLOW_DARK } else { DEFAULT });
        flush();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow, FindWindowW,
        GetWindowRect, MF_STRING, PostMessageW, SetForegroundWindow, TPM_RETURNCMD, TrackPopupMenu,
        WINDOW_EX_STYLE, WM_CANCELMODE, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    /// 本物のメニューを出して、画面の色を読む。
    fn menu_brightness() -> u32 {
        // SAFETY: 自分で作ったウィンドウとメニューだけを使い、最後に片付ける。
        unsafe {
            let (class, name) = (w!("STATIC"), w!("SabiNekoView menu test"));
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
            let ex = WINDOW_EX_STYLE::default();
            let window = CreateWindowExW(
                ex, class, name, style, 0, 0, 500, 400, None, None, None, None,
            )
            .unwrap();
            let _ = SetForegroundWindow(window);
            let menu = CreatePopupMenu().unwrap();
            for i in 1..=8 {
                AppendMenuW(menu, MF_STRING, i, w!("menu item")).unwrap();
            }
            let owner = window.0 as isize;
            let reader = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(2));
                let mut rect = RECT::default();
                let found = FindWindowW(w!("#32768"), None);
                let result = found.and_then(|menu| GetWindowRect(menu, &mut rect));
                let screen = GetDC(None);
                // 文字のない、右の端の近くを縦に読む。
                let mut levels: Vec<u32> = (rect.top + 10..rect.bottom - 10)
                    .map(|y| GetPixel(screen, rect.right - 12, y).0 & 0xff)
                    .collect();
                ReleaseDC(None, screen);
                let owner = windows::Win32::Foundation::HWND(owner as *mut _);
                let _ = PostMessageW(Some(owner), WM_CANCELMODE, WPARAM(0), LPARAM(0));
                result.expect("メニューが見つからない");
                levels.sort_unstable();
                levels[levels.len() / 2]
            });
            let _ = TrackPopupMenu(menu, TPM_RETURNCMD, 100, 100, None, window, None);
            let level = reader.join().unwrap();
            let _ = DestroyMenu(menu);
            let _ = DestroyWindow(window);
            level
        }
    }

    /// CI では、先に Windows のアプリの色をダークにしておく。
    #[test]
    #[ignore = "画面を出し、Windows がダークモードのときだけ通る"]
    fn os_menu_becomes_dark() {
        let before = menu_brightness();
        assert!(set(true));
        let after = menu_brightness();
        println!("brightness: {before} -> {after}");
        assert!(before > 200, "もともと暗い: {before}");
        assert!(after < 80, "明るいまま: {after}");
        assert!(set(false));
        let light = menu_brightness();
        assert!(light > 200, "暗いまま: {light}");
    }
}
