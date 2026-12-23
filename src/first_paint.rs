//! 起動したとき、GPU の準備を待たずに画像を見せる「仮の表示」（Windows）。
//!
//! GPU の準備には、速い PC でも 0.4 秒ほどかかる。その間 eframe はウィンドウを隠しているので、
//! 準備を始める直前にウィンドウを出し、読み終えた画像を OS の機能（GDI）で描いておく。
//! 置く場所と縮小のしかたは本番の画面と同じ計算で決めるので、本番に替わっても絵は動かない。
//! 全画面で始めるときは、eframe がウィンドウを出してから全画面に切り替えるので、その間を隠すように、
//! 画面いっぱいの別のウィンドウ（覆い）を重ねて、そこに描く。本番の画面が全画面になったら外す。
//! うまくいかないときは何も描かず、本番の画面が出るのを待つだけになる。

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Color32, Rect, pos2, vec2};
use image::RgbaImage;

use crate::app::{self, ScaleRules};
use crate::filter::for_rows;
use crate::loader::{self, Picture};
use crate::resample::Params;
use crate::scaler::ScaleKey;
use crate::settings::Settings;
use crate::theme::{self, Palette};
use crate::view::ViewState;

/// GPU のテクスチャの上限（eframe が頼む値と同じ）。
const MAX_TEXTURE_SIDE: u32 = 8192;

/// 高画質に縮小した画素。本番の画面でもそのまま使う。
pub struct Sharp {
    pub key: ScaleKey,
    pub image: RgbaImage,
}

#[derive(Default)]
struct State {
    /// 本番の画面を描き始めるので、もう描いてはいけない。
    finished: bool,
    sharp: Option<Sharp>,
}

/// ウィンドウの中身の大きさ（画素）と拡大率。
#[derive(Debug, Clone, Copy)]
struct Client {
    width: u32,
    height: u32,
    ppp: f32,
}

/// 仮の表示をするスレッドに、出したウィンドウを知らせる。
type WindowSender = Sender<(Target, Client)>;

/// 画像を置く場所。
struct Layout {
    /// 画像を表示する領域と、画像を描く位置（論理ピクセル）。
    area: Rect,
    rect: Rect,
    params: Params,
    /// 透明な部分の背景（設定の市松模様）。
    checker: Checker,
}

/// 透明な部分の背景：1マスの大きさ（論理ピクセル）と2つの色。模様にしないときは色1だけ。
#[derive(Clone, Copy)]
struct Checker {
    cell: f32,
    colors: [[u8; 3]; 2],
    tile: bool,
}

/// 本番の画面（app.rs）と同じ計算で、最初の画像を置く場所を決める。
fn layout(settings: &Settings, client: Client, image: (u32, u32)) -> Option<Layout> {
    let ppp = client.ppp;
    let size = vec2(client.width as f32, client.height as f32) / ppp;
    let fullscreen = settings.starts_fullscreen();
    let (top, bottom) = if fullscreen {
        (0.0, 0.0)
    } else {
        settings.bar_heights()
    };
    let area = Rect::from_min_max(pos2(0.0, top), pos2(size.x, size.y - bottom));
    if !area.is_positive() {
        return None;
    }
    let fit = app::fit_of(settings, fullscreen);
    let mut view = ViewState::default();
    let rect = view.image_rect(vec2(image.0 as f32, image.1 as f32), area, &fit);
    let rect = app::snap_rect(rect, ppp);
    let rules = ScaleRules::new(settings, fullscreen, MAX_TEXTURE_SIDE, ppp);
    let params = rules.plan(image, rect, area, false)?.params;
    let checker = Checker {
        cell: settings.checker_size.clamp(1.0, 256.0),
        colors: [settings.checker_color1, settings.checker_color2],
        tile: settings.checker_tile,
    };
    Some(Layout {
        area,
        rect,
        params,
        checker,
    })
}

/// ウィンドウの中身を1枚の絵（0x00RRGGBB）にする。`image` は `layout.params.region` の範囲の画素。
fn compose(
    client: Client,
    content: Option<(&Layout, &RgbaImage)>,
    area: Rect,
    palette: &Palette,
) -> Vec<u32> {
    let (w, h) = (client.width as usize, client.height as usize);
    let px = |v: f32| (v * client.ppp).round() as i64;
    let color = |c: Color32| u32::from_be_bytes([0, c.r(), c.g(), c.b()]);
    let mut out = vec![color(palette.panel); w * h];
    let top = px(area.min.y).clamp(0, h as i64) as usize;
    let bottom = px(area.max.y).clamp(top as i64, h as i64) as usize;
    out[top * w..bottom * w].fill(color(palette.canvas));
    let Some((layout, image)) = content else {
        return out;
    };

    let checker = layout.checker;
    let cell = (checker.cell * client.ppp).max(1.0);
    let (rx, ry) = (px(layout.rect.min.x), px(layout.rect.min.y));
    let region = layout.params.region;
    let x0 = rx + region.x as i64;
    let y0 = ry + region.y as i64;
    // 画像のうち、左右にはみ出さない範囲。
    let first = (-x0).clamp(0, image.width() as i64) as usize;
    let last = (w as i64 - x0).clamp(first as i64, image.width() as i64) as usize;
    let left = (x0 + first as i64).max(0) as usize;
    let pixels = image.as_raw().as_chunks::<4>().0;
    let stride = image.width() as usize;
    if first == last {
        return out;
    }
    for_rows(&mut out[top * w..bottom * w], w, |row, line| {
        let y = (top + row) as i64;
        let Some(iy) = usize::try_from(y - y0)
            .ok()
            .filter(|iy| *iy < image.height() as usize)
        else {
            return;
        };
        let source = &pixels[iy * stride..][first..last];
        let line = &mut line[left..][..source.len()];
        for (ix, (o, &[r, g, b, a])) in line.iter_mut().zip(source).enumerate() {
            *o = if a == 255 {
                u32::from_be_bytes([0, r, g, b])
            } else {
                // 透明な部分には市松模様が見える。
                let cx = ((left as i64 + ix as i64 - rx) as f32 / cell) as i64;
                let cy = ((y - ry) as f32 / cell) as i64;
                let odd = checker.tile && (cx + cy) % 2 != 0;
                let back = checker.colors[usize::from(odd)];
                let mix = |c: u8, k: u8| {
                    ((c as u32 * a as u32 + k as u32 * (255 - a as u32)) / 255) as u8
                };
                u32::from_be_bytes([0, mix(r, back[0]), mix(g, back[1]), mix(b, back[2])])
            };
        }
    });
    out
}

/// 仮の表示をするスレッド。
fn run(
    settings: &Settings,
    window: &Receiver<(Target, Client)>,
    picture: &Receiver<Picture>,
    state: &Mutex<State>,
) -> Option<()> {
    let (target, client) = window.recv().ok()?;
    let picture = picture.recv().ok()?;
    let original = picture.source.dimensions();
    let layout = layout(settings, client, original)?;
    // 描くのは印を確かめるのと同じロックの中で行い、本番の画面の上には決して描かない。
    let paint = |image: &RgbaImage| {
        let pixels = compose(
            client,
            Some((&layout, image)),
            layout.area,
            theme::palette(),
        );
        let state = state.lock().unwrap_or_else(PoisonError::into_inner);
        if !state.finished {
            target.paint(client, &pixels);
        }
        !state.finished
    };
    // 粗い画像から替わる様子を見せないよう、最初から本番と同じ縮小で出す。
    let params = layout.params;
    let image = picture.source.scale(&params);
    let same = (params.dst_width, params.dst_height) == original;
    // 本番の画面で高画質の縮小を使わない場合は、見せるだけにする。
    if !paint(&image)
        || picture.animated
        || (same && loader::uploads_original(original.0, original.1, MAX_TEXTURE_SIDE))
    {
        return None;
    }
    let key = ScaleKey {
        path: picture.path,
        version: 0,
        params,
    };
    let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
    if !state.finished {
        state.sharp = Some(Sharp { key, image });
    }
    Some(())
}

pub struct FirstPaint {
    state: Arc<Mutex<State>>,
    picture: Sender<Picture>,
    window: WindowSender,
    settings: Settings,
}

impl FirstPaint {
    pub fn start(settings: &Settings) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (window, window_rx) = channel();
        let (picture, picture_rx) = channel();
        let (thread_state, thread_settings) = (state.clone(), settings.clone());
        // スレッドを作れなければ、仮の表示をしないだけ。
        let _ = std::thread::Builder::new()
            .name("first-paint".into())
            .spawn(move || run(&thread_settings, &window_rx, &picture_rx, &thread_state));
        Self {
            state,
            picture,
            window,
            settings: settings.clone(),
        }
    }

    pub fn picture_sender(&self) -> Sender<Picture> {
        self.picture.clone()
    }

    /// 本番の画面を描き始める前に呼ぶ。このあとは何も描かない。
    pub fn finish(self) -> Option<Sharp> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.finished = true;
        state.sharp.take()
    }
}

#[cfg(not(windows))]
struct Target;
#[cfg(not(windows))]
impl Target {
    fn paint(&self, _client: Client, _pixels: &[u32]) {}
}

#[cfg(windows)]
use windows_impl::Target;
#[cfg(all(windows, target_env = "msvc"))]
pub use windows_impl::set_window_icon;
#[cfg(windows)]
pub use windows_impl::{hide_window, paint_title_bar, remove_cover};

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use eframe::egui_wgpu::EguiDisplayHandle;
    use eframe::wgpu::rwh::{DisplayHandle, HandleError, HasDisplayHandle};
    use eframe::wgpu::wgt::WgpuHasDisplayHandle;
    use std::cell::Cell;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_TRANSITIONS_FORCEDISABLED,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GdiFlush, GetDC, GetMonitorInfoW,
        MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ReleaseDC, SetDIBitsToDevice,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, EnumThreadWindows, GetClientRect,
        GetWindowTextW, HWND_TOPMOST, IsZoomed, LWA_ALPHA, RegisterClassW, SW_HIDE, SW_SHOW,
        SW_SHOWMAXIMIZED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos,
        ShowWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::{BOOL, w};

    /// 描く先のウィンドウ。
    #[derive(Clone, Copy)]
    pub struct Target(HWND);
    // SAFETY: HWND は番号で、GDI で描くのはどのスレッドからでもできる。
    // 描くのは本番の画面が始まる前だけなので、ウィンドウはまだある（無ければ GetDC が失敗する）。
    unsafe impl Send for Target {}

    impl Target {
        pub fn paint(&self, client: Client, pixels: &[u32]) {
            let (w, h) = (client.width, client.height);
            if w == 0 || h == 0 || pixels.len() != w as usize * h as usize {
                return;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // 上の行から並べる
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            // SAFETY: 画素の数は上で確かめた。DC は使い終えたら返す。
            unsafe {
                let dc = GetDC(Some(self.0));
                if dc.is_invalid() {
                    return;
                }
                let bits = pixels.as_ptr().cast();
                SetDIBitsToDevice(dc, 0, 0, w, h, 0, 0, 0, h, bits, &info, DIB_RGB_COLORS);
                let _ = GdiFlush();
                ReleaseDC(Some(self.0), dc);
            }
        }
    }

    /// 今のスレッドが作った、このアプリのウィンドウ（タイトルの最後がアプリ名）。
    fn find_window() -> Option<HWND> {
        unsafe extern "system" fn check(hwnd: HWND, found: LPARAM) -> BOOL {
            let mut text = [0u16; 2048];
            // SAFETY: found は、下の呼び出しが終わるまで有効な変数を指している。
            unsafe {
                let n = GetWindowTextW(hwnd, &mut text) as usize;
                if String::from_utf16_lossy(&text[..n]).ends_with(crate::app_info::APP_NAME) {
                    *(found.0 as *mut Option<HWND>) = Some(hwnd);
                    return false.into();
                }
            }
            true.into()
        }
        let mut found: Option<HWND> = None;
        // SAFETY: check は、この呼び出しの間だけ found に書く。
        unsafe {
            let _ = EnumThreadWindows(
                GetCurrentThreadId(),
                Some(check),
                LPARAM(&raw mut found as isize),
            );
        }
        found
    }

    /// 実行ファイルに埋め込んだアイコン（build.rs の番号1）を、ウィンドウに付ける。
    /// タイトルバー用とタスクバー用に、それぞれの大きさに合う絵を Windows に選ばせる。
    #[cfg(target_env = "msvc")]
    pub fn set_window_icon() {
        use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
        use windows::Win32::UI::WindowsAndMessaging::{
            ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON, SM_CXSMICON,
            SendMessageW, WM_SETICON,
        };
        use windows::core::PCWSTR;

        let Some(hwnd) = find_window() else { return };
        // SAFETY: 自分のスレッドのウィンドウと、自分の実行ファイルのリソースだけを使う。
        // アイコンはウィンドウが使い続けるので、終わるまで捨てない。
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else {
                return;
            };
            let dpi = GetDpiForWindow(hwnd);
            for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
                let size = GetSystemMetricsForDpi(metric, dpi);
                let id = PCWSTR(std::ptr::without_provenance(1));
                if let Ok(icon) = LoadImageW(
                    Some(module.into()),
                    id,
                    IMAGE_ICON,
                    size,
                    size,
                    LR_DEFAULTCOLOR,
                ) {
                    SendMessageW(
                        hwnd,
                        WM_SETICON,
                        Some(WPARAM(kind as usize)),
                        Some(LPARAM(icon.0 as isize)),
                    );
                }
            }
        }
    }

    /// eframe が、ウィンドウを作ったあと GPU の準備を始めるときに複製する部品。
    /// そのときにウィンドウを出す（ウィンドウを出すのは、作ったスレッドで行う必要がある）。
    /// 複製は何度かされるので、ウィンドウが見つかった最初の1回だけ働く。
    pub struct ShowEarly {
        window: Arc<Mutex<Option<WindowSender>>>,
        settings: Arc<Settings>,
    }

    impl std::fmt::Debug for ShowEarly {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("ShowEarly")
        }
    }

    impl HasDisplayHandle for ShowEarly {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Ok(DisplayHandle::windows())
        }
    }

    /// wgpu に渡す、Windows の画面（中身は無い）。
    #[derive(Debug)]
    struct Display;
    impl HasDisplayHandle for Display {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Ok(DisplayHandle::windows())
        }
    }

    impl EguiDisplayHandle for ShowEarly {
        fn clone_for_wgpu(&self) -> Box<dyn WgpuHasDisplayHandle> {
            self.show();
            Box::new(Display)
        }

        fn clone_display_handle(&self) -> Box<dyn EguiDisplayHandle> {
            self.show();
            Box::new(Self {
                window: self.window.clone(),
                settings: self.settings.clone(),
            })
        }
    }

    impl ShowEarly {
        fn show(&self) {
            let mut slot = self.window.lock().unwrap_or_else(PoisonError::into_inner);
            if slot.is_none() {
                return; // もう出した。
            }
            let Some(hwnd) = find_window() else { return };
            let Some(window) = slot.take() else { return };
            if self.settings.starts_fullscreen() {
                if let Some((target, client)) = cover(hwnd) {
                    self.begin(target, client, &window);
                }
                return;
            }
            let mut rect = RECT::default();
            // SAFETY: hwnd は今のスレッドのウィンドウで、受け取り先はこの関数の中の変数。
            let client = unsafe {
                // タイトルバーも最初から、配色に合わせる。
                set_flag(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, theme::palette().dark);
                paint_title_bar(hwnd.0 as isize);
                // ただの SW_SHOW は、起動した側（エクスプローラーなど）の指定で「元の大きさで表示」に
                // 読み替えられ、最大化が解けることがある。最初の1回は指定が無視されることもあるので、
                // 最大化されていなければもう一度頼む。
                if self.settings.restore_window_state && self.settings.window_maximized {
                    let _ = ShowWindow(hwnd, SW_SHOWMAXIMIZED);
                    if !IsZoomed(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_SHOWMAXIMIZED);
                    }
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
                if GetClientRect(hwnd, &mut rect).is_err() {
                    return;
                }
                Client {
                    width: rect.right.max(0) as u32,
                    height: rect.bottom.max(0) as u32,
                    ppp: GetDpiForWindow(hwnd).max(96) as f32 / 96.0,
                }
            };
            self.begin(Target(hwnd), client, &window);
        }

        /// 画像を読み終えるまでは、背景だけを見せる。
        fn begin(&self, target: Target, client: Client, window: &WindowSender) {
            if let Some(l) = layout(&self.settings, client, (1, 1)) {
                target.paint(client, &compose(client, None, l.area, theme::palette()));
            }
            let _ = window.send((target, client));
        }
    }

    fn set_flag(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, on: bool) {
        set_attribute(hwnd, attribute, BOOL::from(on).0 as u32);
    }

    /// BOOL と COLORREF は、どちらも 32 ビット。古い Windows に無い属性は、失敗するだけ。
    fn set_attribute(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) {
        // SAFETY: 渡すのは、この呼び出しの間有効な値とその大きさ。
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                attribute,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            );
        }
    }

    /// タイトルバーを、今の配色の帯と文字の色にする（Windows 11 から）。
    pub fn paint_title_bar(window: isize) {
        let palette = theme::palette();
        let color = |c: Color32| u32::from_le_bytes([c.r(), c.g(), c.b(), 0]);
        let hwnd = HWND(window as *mut _);
        set_attribute(hwnd, DWMWA_CAPTION_COLOR, color(palette.panel));
        set_attribute(hwnd, DWMWA_TEXT_COLOR, color(palette.text));
    }

    thread_local! {
        /// 全画面で始めるときの覆いと、その下の本番のウィンドウ。
        static COVER: Cell<Option<(HWND, HWND)>> = const { Cell::new(None) };
    }

    /// `main` のあるモニターいっぱいに、覆いを出す。
    /// クリックは下に通し、キーの入力先にもならない。タスクバーにも出ない。
    fn cover(main: HWND) -> Option<(Target, Client)> {
        unsafe extern "system" fn procedure(
            hwnd: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            // SAFETY: 受け取ったものを、そのまま OS の既定の処理に渡す。
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: 渡すものは、どれも呼び出しの間有効。作ったウィンドウは `remove_cover` が片付ける。
        unsafe {
            let monitor = MonitorFromWindow(main, MONITOR_DEFAULTTONEAREST);
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let r = info.rcMonitor;
            let (width, height) = (r.right - r.left, r.bottom - r.top);
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(None).ok()?.into(),
                lpszClassName: w!("SabiCover"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW,
                class.lpszClassName,
                None,
                WS_POPUP,
                r.left,
                r.top,
                width,
                height,
                None,
                None,
                Some(class.hInstance),
                None,
            )
            .ok()?;
            COVER.set(Some((hwnd, main)));
            // 覆いを外したときに、現れる途中や広がる途中の姿が見えないようにする。
            set_flag(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, true);
            set_flag(main, DWMWA_TRANSITIONS_FORCEDISABLED, true);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                r.left,
                r.top,
                width,
                height,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
            let client = Client {
                width: width.max(0) as u32,
                height: height.max(0) as u32,
                ppp: GetDpiForWindow(main).max(96) as f32 / 96.0,
            };
            Some((Target(hwnd), client))
        }
    }

    /// 全画面で始めるときの覆いを外す（ウィンドウを作ったスレッドで呼ぶ）。
    pub fn remove_cover() {
        if let Some((cover, main)) = COVER.take() {
            // SAFETY: このスレッドが作ったウィンドウで、片付けるのは1回だけ。
            unsafe {
                let _ = DestroyWindow(cover);
            }
            set_flag(main, DWMWA_TRANSITIONS_FORCEDISABLED, false);
        }
    }

    /// ウィンドウをすぐに消す。終わるときは、画像のメモリや GPU の後片付けに時間がかかり、
    /// そのあとまでウィンドウが残るので、先に見えなくする。
    pub fn hide_window() {
        remove_cover();
        if let Some(hwnd) = find_window() {
            // SAFETY: hwnd は今のスレッドのウィンドウ。
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    impl FirstPaint {
        pub fn show_early(&self) -> ShowEarly {
            ShowEarly {
                window: Arc::new(Mutex::new(Some(self.window.clone()))),
                settings: Arc::new(self.settings.clone()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use image::Rgba;

    const fn gray(v: u8) -> u32 {
        u32::from_be_bytes([0, v, v, v])
    }

    const CLIENT: Client = Client {
        width: 1000,
        height: 700,
        ppp: 1.0,
    };

    fn settings() -> Settings {
        Settings {
            menu_bar_height: 20.0,
            show_toolbar: false,
            status_bar_height: 30.0,
            ..Default::default()
        }
    }

    #[test]
    fn large_photo_fits_between_the_bars() {
        let l = layout(&settings(), CLIENT, (6000, 4000)).unwrap();
        assert_eq!(
            l.area,
            Rect::from_min_max(pos2(0.0, 20.0), pos2(1000.0, 670.0))
        );
        // 高さ 650 に合わせる（幅は 975）。
        assert_eq!((l.params.dst_width, l.params.dst_height), (975, 650));
        assert_eq!(l.rect.min.y, 20.0);
    }

    #[test]
    fn fullscreen_start_uses_the_whole_screen() {
        let mut s = settings();
        s.restore_window_state = true;
        s.window_fullscreen = true;
        let l = layout(&s, CLIENT, (6000, 4000)).unwrap();
        assert_eq!(
            l.area,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 700.0))
        );
        assert_eq!((l.params.dst_width, l.params.dst_height), (1000, 666));
    }

    #[test]
    fn composed_picture_is_placed_in_the_area() {
        let l = layout(&settings(), CLIENT, (100, 100)).unwrap();
        let mut image = RgbaImage::from_pixel(100, 100, Rgba([10, 20, 30, 255]));
        image.put_pixel(0, 0, Rgba([255, 255, 255, 0]));
        let palette = Theme::Dark.palette();
        let out = compose(CLIENT, Some((&l, &image)), l.area, palette);
        let at = |x: usize, y: usize| out[y * 1000 + x];
        let bar = palette.panel.r();
        assert_eq!(at(500, 5), gray(bar));
        assert_eq!(at(500, 690), gray(bar));
        assert_eq!(at(5, 345), gray(palette.canvas.r()));
        assert_eq!(at(500, 345), 0x000a141e);
        // 透明な画素は市松模様になる。
        assert_eq!(at(450, 295), gray(0x66));
        assert_eq!(at(449, 295), gray(palette.canvas.r()));
    }

    #[test]
    fn composed_picture_is_cut_at_the_edges() {
        let mut l = layout(&settings(), CLIENT, (100, 100)).unwrap();
        l.rect = l.rect.translate(vec2(-500.0, -350.0));
        let image = RgbaImage::from_fn(100, 100, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        let palette = Theme::Dark.palette();
        let out = compose(CLIENT, Some((&l, &image)), l.area, palette);
        // 画像の (50, y) が左端に来る。上のバー（20）には重ならない。
        let y = 25 - l.rect.min.y as i64;
        assert_eq!(out[25 * 1000], u32::from_be_bytes([0, 50, y as u8, 0]));
        assert_eq!(out[5 * 1000], gray(palette.panel.r()));
        assert_eq!(out[25 * 1000 + 50], gray(palette.canvas.r()));
    }
}
