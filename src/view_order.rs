//! エクスプローラーから開いたとき、そのウィンドウの並び順を反映する（シート No.209、Windows だけ）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// あるフォルダーの、エクスプローラーでの並び順。
#[derive(Debug, PartialEq, Eq)]
pub struct ViewOrder {
    pub dir: PathBuf,
    /// 小文字にしたファイル名と、その位置。
    index: HashMap<String, usize>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl ViewOrder {
    pub fn new(dir: PathBuf, names: impl IntoIterator<Item = String>) -> Self {
        let index = names
            .into_iter()
            .enumerate()
            .map(|(i, name)| (name.to_lowercase(), i))
            .collect();
        Self { dir, index }
    }

    /// 並び順での位置。エクスプローラーに出ていないファイルは、最後に回す。
    pub fn position(&self, path: &Path) -> usize {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.index
            .get(&name.to_lowercase())
            .copied()
            .unwrap_or(usize::MAX)
    }
}

/// 今、手前にあるウィンドウの番号（無ければ 0）。起動してすぐ、自分のウィンドウを出す前に調べる。
pub fn foreground_window() -> u64 {
    #[cfg(windows)]
    {
        // SAFETY: 引数の無い問い合わせ。
        let hwnd = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        hwnd.0 as usize as u64
    }
    #[cfg(not(windows))]
    0
}

/// `file` のフォルダーを開いているエクスプローラーから、並び順を読む。
/// `foreground` は、ファイルを開いたときに手前にあったウィンドウ。
/// エクスプローラーの返事を待つので、画面のスレッドでは呼ばない。
#[cfg(windows)]
pub fn read(file: &Path, foreground: u64) -> Option<ViewOrder> {
    win::read(file, foreground)
}

#[cfg(not(windows))]
pub fn read(_file: &Path, _foreground: u64) -> Option<ViewOrder> {
    None
}

#[cfg(windows)]
mod win {
    use std::path::{Path, PathBuf};

    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize, IServiceProvider,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{
        IFolderView2, IPersistFolder2, IShellBrowser, IShellItemArray, IShellWindows,
        SHGetNameFromIDList, SID_STopLevelBrowser, SIGDN, SIGDN_FILESYSPATH,
        SIGDN_PARENTRELATIVEPARSING, SVGIO_ALLVIEW, SVGIO_FLAG_VIEWORDER, SVGIO_SELECTION,
        ShellWindows,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GW_HWNDPREV, GetAncestor, GetWindow, IsWindowVisible,
    };
    use windows::core::{Interface, PWSTR, Result};

    use super::ViewOrder;

    /// COM を使う間だけ用意しておく。
    struct Com;

    impl Com {
        fn start() -> Option<Self> {
            // SAFETY: 成功したときだけ、同じスレッドで CoUninitialize を1回呼ぶ。
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
                .is_ok()
                .then_some(Self)
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: start の CoInitializeEx と組になっている。
            unsafe { CoUninitialize() }
        }
    }

    /// COM から受け取った文字列を取り出して、メモリを返す。
    fn take_string(text: PWSTR) -> Option<String> {
        // SAFETY: シェルが返した 0 で終わる文字列で、返すのはここだけ。
        unsafe {
            let s = text.to_string().ok();
            CoTaskMemFree(Some(text.0 as *const _));
            s
        }
    }

    /// 同じフォルダーを開いているウィンドウ（Windows 11 ではタブ）が複数あるときの、選ぶ順。
    /// 大きいほうを選ぶ：手前にあったウィンドウ、見えているタブ、そのファイルを選んでいる、重なりが上。
    type Rank = (bool, bool, bool, std::cmp::Reverse<usize>);

    pub fn read(file: &Path, foreground: u64) -> Option<ViewOrder> {
        let _com = Com::start()?;
        let dir = file.parent()?;
        // SAFETY: COM の普通の呼び出し。どれも失敗すれば Err になる。
        unsafe {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
            let mut best: Option<(Rank, IFolderView2)> = None;
            for i in 0..windows.Count().ok()? {
                // 閉じている途中のものなど、読めないものは飛ばす。
                let Ok((rank, view)) = inspect(&windows, i, dir, file, foreground) else {
                    continue;
                };
                if best.as_ref().is_none_or(|(r, _)| rank > *r) {
                    best = Some((rank, view));
                }
            }
            let (_, view) = best?;
            let items: IShellItemArray = view.Items(SVGIO_ALLVIEW | SVGIO_FLAG_VIEWORDER).ok()?;
            let names = names_of(&items, SIGDN_PARENTRELATIVEPARSING).ok()?;
            Some(ViewOrder::new(dir.to_path_buf(), names))
        }
    }

    /// `i` 番目のウィンドウが `dir` を開いていれば、選ぶ順と、その表示を返す。
    unsafe fn inspect(
        windows: &IShellWindows,
        i: i32,
        dir: &Path,
        file: &Path,
        foreground: u64,
    ) -> Result<(Rank, IFolderView2)> {
        // SAFETY: 呼び出し元と同じ。
        unsafe {
            let provider: IServiceProvider = windows.Item(&VARIANT::from(i))?.cast()?;
            let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
            let view: IFolderView2 = browser.QueryActiveShellView()?.cast()?;
            let folder: IPersistFolder2 = view.GetFolder()?;
            let id = folder.GetCurFolder()?;
            let path = SHGetNameFromIDList(id, SIGDN_FILESYSPATH);
            CoTaskMemFree(Some(id as *const _));
            let path = take_string(path?).map(PathBuf::from);
            if !path.is_some_and(|p| same_path(&p, dir)) {
                return Err(windows::core::Error::empty());
            }
            let tab = browser.GetWindow()?;
            let top = GetAncestor(tab, GA_ROOT);
            let selected = view
                .Items::<IShellItemArray>(SVGIO_SELECTION)
                .and_then(|items| names_of(&items, SIGDN_FILESYSPATH))
                .is_ok_and(|names| names.iter().any(|n| same_path(Path::new(n), file)));
            let rank = (
                top.0 as usize as u64 == foreground,
                IsWindowVisible(tab).as_bool(),
                selected,
                std::cmp::Reverse(depth(top)),
            );
            Ok((rank, view))
        }
    }

    /// 上に重なっているウィンドウの数。
    unsafe fn depth(mut hwnd: HWND) -> usize {
        let mut n = 0;
        // SAFETY: 無くなったウィンドウなら Err になって終わる。並びが途中で変わっても、上限で止まる。
        while let Ok(above) = unsafe { GetWindow(hwnd, GW_HWNDPREV) }
            && n < 10_000
        {
            hwnd = above;
            n += 1;
        }
        n
    }

    unsafe fn names_of(items: &IShellItemArray, form: SIGDN) -> Result<Vec<String>> {
        // SAFETY: 呼び出し元と同じ。
        unsafe {
            let count = items.GetCount()?;
            Ok((0..count)
                .filter_map(|i| items.GetItemAt(i).ok()?.GetDisplayName(form).ok())
                .filter_map(take_string)
                .collect())
        }
    }

    /// 大文字小文字と、末尾の区切りの違いを無視して比べる。
    fn same_path(a: &Path, b: &Path) -> bool {
        let key = |p: &Path| -> Vec<String> {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
                .collect()
        };
        key(a) == key(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_files_go_last() {
        let names = ["B.png", "a.png"].map(String::from);
        let order = ViewOrder::new(PathBuf::from("/d"), names);
        assert_eq!(order.position(Path::new("/d/b.PNG")), 0);
        assert_eq!(order.position(Path::new("/d/a.png")), 1);
        assert_eq!(order.position(Path::new("/d/new.png")), usize::MAX);
    }
}
