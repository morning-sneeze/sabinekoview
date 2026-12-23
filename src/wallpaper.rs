//! 表示中の画像を、デスクトップの壁紙にする。
//!
//! 画像は PNG にして設定ファイルと同じフォルダーに置き、その場所を OS に伝える。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, RgbaImage};

use crate::app_info;

/// 壁紙の置き方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Center,
    Tile,
    /// 縦横比を変えて、画面いっぱいにする。
    Stretch,
    /// 縦横比を保って、画面を埋める（はみ出した分は切れる）。
    Fill,
    /// 縦横比を保って、全体を収める。
    Fit,
    /// 複数の画面にまたがる。
    Span,
}

impl Placement {
    pub const ALL: [(Placement, &'static str); 6] = [
        (Placement::Center, "menu-wallpaper-center"),
        (Placement::Tile, "menu-wallpaper-tile"),
        (Placement::Stretch, "menu-wallpaper-stretch"),
        (Placement::Fill, "menu-wallpaper-fill"),
        (Placement::Fit, "menu-wallpaper-fit"),
        (Placement::Span, "menu-wallpaper-span"),
    ];
}

/// 壁紙を変える方法。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Way {
    /// 置き方も選べる。
    Direct,
    /// デスクトップの窓口に頼む。置き方はデスクトップが決める。
    Portal,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Failure {
    /// 使う人がやめた。
    Canceled,
    Unsupported,
    /// この環境では、壁紙を外せない。
    CannotRemove,
    Failed(String),
}

/// 終わったこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    Set,
    /// 壁紙を外し、画像を消した。
    Removed,
    /// 今の壁紙はほかの画像だったので、残っていた画像だけを消した。
    FilesOnly,
}

static WAY: OnceLock<Way> = OnceLock::new();

/// この環境で使う方法。初めてのときは、調べ終わるまで待つ。
fn way() -> Way {
    *WAY.get_or_init(os::find_way)
}

/// 調べてあれば、この環境で使う方法。まだなら別のスレッドで調べ始め、終わったら `done` を呼ぶ。
pub fn known_way(done: impl FnOnce() + Send + 'static) -> Option<Way> {
    static STARTED: OnceLock<()> = OnceLock::new();
    let known = WAY.get().copied();
    if known.is_none() && STARTED.set(()).is_ok() {
        std::thread::spawn(move || {
            way();
            done();
        });
    }
    known
}

/// 置いてある壁紙の画像。
pub fn files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    app_info::wallpaper_file_names()
        .map(|name| dir.join(name))
        .into_iter()
        .filter(|p| p.exists())
}

/// `dir` に置いた画像が今の壁紙なら、壁紙をなくして背景の色だけにする。ほかの画像なら触らない。
/// どちらでも、置いた画像は消す。今の壁紙が分からないときは、使っているおそれがあるので消さない。
/// 時間がかかるので、画面とは別のスレッドで呼ぶこと。
pub fn remove(dir: &Path) -> Result<Done, Failure> {
    let ours: Vec<PathBuf> = files(dir).collect();
    let current = os::current()?;
    let used = current.iter().filter(|c| ours.iter().any(|o| same(c, o)));
    let done = match used.count() {
        0 => Done::FilesOnly,
        n if n == current.len() => {
            os::clear()?;
            Done::Removed
        }
        // 画面ごとに違う壁紙のうちの一部だけは、外せない。
        _ => return Err(Failure::CannotRemove),
    };
    ours.iter()
        .try_for_each(std::fs::remove_file)
        .map_err(|e| Failure::Failed(e.to_string()))?;
    Ok(done)
}

/// 同じ画像か。Linux の窓口は、渡した画像を別の場所に写して壁紙にするので、中身も比べる。
fn same(a: &Path, b: &Path) -> bool {
    let place = |p: &Path| p.canonicalize().ok();
    if a == b || place(a).is_some_and(|a| Some(a) == place(b)) {
        return true;
    }
    let size = |p: &Path| std::fs::metadata(p).ok().map(|m| m.len());
    size(a).is_some_and(|n| Some(n) == size(b))
        && std::fs::read(a).is_ok_and(|a| std::fs::read(b).is_ok_and(|b| a == b))
}

/// 壁紙にする。画像は `dir` に置く。時間がかかるので、画面とは別のスレッドで呼ぶこと。
pub fn set(
    image: &RgbaImage,
    dir: &Path,
    placement: Placement,
    owner: isize,
) -> Result<Done, Failure> {
    let way = way();
    if way == Way::Unsupported {
        return Err(Failure::Unsupported);
    }
    let [first, second] = app_info::wallpaper_file_names().map(|name| dir.join(name));
    let (new, old) = match first.exists() {
        true => (second, first),
        false => (first, second),
    };
    let result = write(image, &new)
        .map_err(Failure::Failed)
        .and_then(|()| os::set(way, &new, placement, owner));
    // 使わなくなった方を片付ける。消せなくても、次に壁紙を変えたときに上書きされる。
    let _ = std::fs::remove_file(if result.is_ok() { old } else { new });
    result.map(|()| Done::Set)
}

fn write(image: &RgbaImage, path: &Path) -> Result<(), String> {
    let png = encode(image)?;
    std::fs::write(path, png).map_err(|e| e.to_string())
}

/// PNG にする。透明なところは白にする（背景の色は、デスクトップによって違うため）。
fn encode(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let rgb: Vec<u8> = image.pixels().flat_map(|p| on_white(p.0)).collect();
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
        .write_image(&rgb, image.width(), image.height(), ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(png)
}

/// 白い紙に重ねた色。
pub fn on_white([r, g, b, a]: [u8; 4]) -> [u8; 3] {
    let a = u32::from(a);
    [r, g, b].map(|c| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8)
}

#[cfg(windows)]
mod os {
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, DWPOS_TILE,
        DesktopWallpaper, IDesktopWallpaper,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
    };
    use windows::core::{HSTRING, PCWSTR, PWSTR, Result, w};

    use super::*;

    pub fn find_way() -> Way {
        Way::Direct
    }

    pub fn set(
        _way: Way,
        path: &Path,
        placement: Placement,
        _owner: isize,
    ) -> std::result::Result<(), Failure> {
        with_desktop(|desktop| change(desktop, path, placement))
    }

    /// 今の壁紙。画面ごとに違うときは、そのすべて。壁紙が無ければ空。
    pub fn current() -> std::result::Result<Vec<PathBuf>, Failure> {
        with_desktop(|desktop| {
            // SAFETY: with_desktop が COM を使い始めている。
            unsafe {
                let all = take(desktop.GetWallpaper(PCWSTR::null())?);
                if !all.is_empty() {
                    return Ok(vec![all.into()]);
                }
                let mut found = Vec::new();
                for i in 0..desktop.GetMonitorDevicePathCount()? {
                    let monitor = HSTRING::from(take(desktop.GetMonitorDevicePathAt(i)?));
                    // つながっていない画面は、答えないことがある。
                    let path = desktop.GetWallpaper(&monitor).map(|p| take(p));
                    found.extend(path.ok().filter(|p| !p.is_empty()).map(PathBuf::from));
                }
                Ok(found)
            }
        })
    }

    /// 壁紙をなくし、背景の色だけにする。
    pub fn clear() -> std::result::Result<(), Failure> {
        // SAFETY: 空の文字列を渡すと壁紙がなくなる決まり。文字列は書き換えられない。
        unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(w!("").as_ptr().cast_mut().cast()),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
        }
        .map_err(|e| Failure::Failed(e.message()))
    }

    fn with_desktop<T>(
        work: impl FnOnce(&IDesktopWallpaper) -> Result<T>,
    ) -> std::result::Result<T, Failure> {
        // SAFETY: このスレッドで COM を使い始め、使い終わってから終える。
        let result = unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .and_then(|()| {
                    let result = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)
                        .and_then(|desktop: IDesktopWallpaper| work(&desktop));
                    CoUninitialize();
                    result
                })
        };
        result.map_err(|e| Failure::Failed(e.message()))
    }

    /// 受け取った文字列を写して、元の領域を返す。
    ///
    /// # Safety
    /// `text` は、COM から受け取った文字列か null。
    unsafe fn take(text: PWSTR) -> String {
        if text.is_null() {
            return String::new();
        }
        // SAFETY: 終わりに 0 のある文字列で、受け取った側が CoTaskMemFree で返す決まり。
        unsafe {
            let copy = String::from_utf16_lossy(text.as_wide());
            CoTaskMemFree(Some(text.as_ptr().cast()));
            copy
        }
    }

    fn change(desktop: &IDesktopWallpaper, path: &Path, placement: Placement) -> Result<()> {
        let position = match placement {
            Placement::Center => DWPOS_CENTER,
            Placement::Tile => DWPOS_TILE,
            Placement::Stretch => DWPOS_STRETCH,
            Placement::Fill => DWPOS_FILL,
            Placement::Fit => DWPOS_FIT,
            Placement::Span => DWPOS_SPAN,
        };
        let path = HSTRING::from(path.as_os_str());
        // SAFETY: with_desktop が COM を使い始めている。path は呼び出しの間有効。
        unsafe {
            desktop.SetPosition(position)?;
            // 画面を指定しないので、すべての画面に同じ壁紙を付ける。
            desktop.SetWallpaper(PCWSTR::null(), PCWSTR(path.as_ptr()))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// 本物の壁紙を変えるので、ふだんは走らせない（GitHub Actions の Windows で走らせる）。
        #[test]
        #[ignore = "changes the real wallpaper"]
        fn set_and_remove() {
            let dir = tempfile::tempdir().unwrap();
            let image = |c| RgbaImage::from_pixel(64, 48, image::Rgba([c, 0, 0, 255]));
            // 2回続けて変えてから外す。外したあとも、また壁紙にできる。
            for c in [10, 20] {
                let done = set(&image(c), dir.path(), Placement::Fill, 0);
                assert_eq!(done, Ok(Done::Set));
                let ours: Vec<PathBuf> = files(dir.path()).collect();
                let now = current().unwrap();
                assert!(ours.len() == 1 && now.len() == 1 && same(&now[0], &ours[0]));
            }
            assert_eq!(remove(dir.path()), Ok(Done::Removed));
            assert_eq!(current(), Ok(Vec::new()));
            assert_eq!(files(dir.path()).count(), 0);
            set(&image(30), dir.path(), Placement::Fit, 0).unwrap();
            assert_eq!(current().unwrap().len(), 1);

            // ほかの画像の壁紙には触らない。
            let other = tempfile::tempdir().unwrap();
            let [name, _] = app_info::wallpaper_file_names();
            std::fs::write(other.path().join(name), b"old").unwrap();
            assert_eq!(remove(other.path()), Ok(Done::FilesOnly));
            assert_eq!(files(other.path()).count(), 0);
            assert_eq!(current().unwrap().len(), 1);
            assert_eq!(remove(dir.path()), Ok(Done::Removed));
        }

        /// 壁紙のなくし方を比べるための、一時的な試験。
        #[test]
        #[ignore = "changes the real wallpaper"]
        fn probe() {
            use windows::Win32::UI::WindowsAndMessaging::SPI_GETDESKWALLPAPER;
            let dir = tempfile::tempdir().unwrap();
            let image = RgbaImage::from_pixel(64, 48, image::Rgba([9, 0, 0, 255]));
            let show = |what: &str| {
                for wait in [0, 500, 2000] {
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                    let mut buf = [0u16; 512];
                    let got = unsafe {
                        SystemParametersInfoW(
                            SPI_GETDESKWALLPAPER,
                            512,
                            Some(buf.as_mut_ptr().cast()),
                            Default::default(),
                        )
                    };
                    let spi = String::from_utf16_lossy(&buf);
                    let spi = spi.trim_end_matches('\0');
                    let status = with_desktop(|d| unsafe { d.GetStatus() });
                    let all =
                        with_desktop(|d| unsafe { Ok(take(d.GetWallpaper(PCWSTR::null())?)) });
                    println!(
                        "{what} +{wait}: current {:?} all {all:?} spi {got:?} {spi:?} status {status:?}",
                        current()
                    );
                }
            };
            show("start");
            let again = || println!("set {:?}", set(&image, dir.path(), Placement::Fill, 0));
            again();
            show("set");
            println!("spi clear {:?}", clear());
            show("spi clear");
            again();
            show("set 2");
            let r = with_desktop(|d| unsafe { d.SetWallpaper(PCWSTR::null(), w!("")) });
            println!("empty {r:?}");
            show("empty");
            again();
            let r = with_desktop(|d| unsafe { d.Enable(false) });
            println!("disable {r:?}");
            show("disable");
            again();
            show("set 4");
            let explorer = std::process::Command::new("tasklist").output().unwrap();
            let list = String::from_utf8_lossy(&explorer.stdout).to_lowercase();
            println!("explorer running: {}", list.contains("explorer.exe"));
        }

        /// `super::set` は OS に伝えるだけの方なので、画像を書くところから行う方を使う。
        fn set(
            image: &RgbaImage,
            dir: &Path,
            placement: Placement,
            owner: isize,
        ) -> std::result::Result<Done, Failure> {
            crate::wallpaper::set(image, dir, placement, owner)
        }
    }
}

#[cfg(not(windows))]
mod os {
    use std::ffi::OsString;
    use std::fs::File;
    use std::os::fd::AsFd;
    use std::os::unix::ffi::OsStringExt;
    use std::process::Command;

    use zbus::{Fd, Variant};

    use super::*;
    use crate::portal::{self, Portal};
    use crate::trash;

    impl From<portal::Failure> for Failure {
        fn from(e: portal::Failure) -> Self {
            match e {
                portal::Failure::Canceled => Self::Canceled,
                portal::Failure::Unsupported => Self::Unsupported,
                portal::Failure::Failed(reason) => Self::Failed(reason),
            }
        }
    }

    /// 窓口に頼めないときに、設定を直接書き換えるデスクトップ。
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Desktop {
        Cinnamon,
        Mate,
    }

    impl Desktop {
        fn current() -> Option<Self> {
            Self::named(&std::env::var("XDG_CURRENT_DESKTOP").ok()?)
        }

        /// `XDG_CURRENT_DESKTOP` の値（`:` で区切った名前）から。
        fn named(names: &str) -> Option<Self> {
            names.split(':').find_map(|name| match name {
                "X-Cinnamon" | "Cinnamon" => Some(Self::Cinnamon),
                "MATE" => Some(Self::Mate),
                _ => None,
            })
        }

        /// 設定の場所と、画像の場所を書く名前。
        fn image_key(self) -> [&'static str; 2] {
            match self {
                Self::Cinnamon => ["org.cinnamon.desktop.background", "picture-uri"],
                Self::Mate => ["org.mate.background", "picture-filename"],
            }
        }

        /// 書き換える設定（場所・名前・値）。
        fn settings(self, path: &Path, placement: Placement) -> [[String; 3]; 2] {
            let option = match placement {
                Placement::Center => "centered",
                Placement::Tile => "wallpaper",
                Placement::Stretch => "stretched",
                Placement::Fill => "zoom",
                Placement::Fit => "scaled",
                Placement::Span => "spanned",
            };
            let [schema, key] = self.image_key();
            let value = match self {
                Self::Cinnamon => format!("file://{}", trash::encode(path.as_os_str())),
                Self::Mate => path.to_string_lossy().into_owned(),
            };
            let value = value.replace('\\', r"\\").replace('\'', r"\'");
            [("picture-options", option), (key, &value)]
                .map(|(key, value)| [schema.to_owned(), key.to_owned(), format!("'{value}'")])
        }
    }

    pub fn find_way() -> Way {
        if portal::has("Wallpaper") {
            Way::Portal
        } else if Desktop::current().is_some() {
            Way::Direct
        } else {
            Way::Unsupported
        }
    }

    pub fn set(way: Way, path: &Path, placement: Placement, owner: isize) -> Result<(), Failure> {
        let desktop = Desktop::current().filter(|_| way == Way::Direct);
        let Some(desktop) = desktop else {
            return ask_portal(path, owner);
        };
        for [schema, key, value] in desktop.settings(path, placement) {
            gsettings(&["set", &schema, &key, &value])?;
        }
        Ok(())
    }

    /// 今の壁紙。無ければ空。窓口には尋ねる方法が無いので、設定を読めるデスクトップでだけ分かる。
    pub fn current() -> Result<Vec<PathBuf>, Failure> {
        let desktop = Desktop::current().ok_or(Failure::CannotRemove)?;
        let [schema, key] = desktop.image_key();
        if unquote(&gsettings(&["get", schema, "picture-options"])?) == "none" {
            return Ok(Vec::new());
        }
        let value = unquote(&gsettings(&["get", schema, key])?);
        Ok(Some(value)
            .filter(|v| !v.is_empty())
            .map(|v| v.strip_prefix("file://").map_or((&v).into(), decode))
            .into_iter()
            .collect())
    }

    /// 壁紙をなくし、背景の色だけにする。画像の場所は、無くなるファイルを指さないよう初めの値に戻す。
    pub fn clear() -> Result<(), Failure> {
        let desktop = Desktop::current().ok_or(Failure::CannotRemove)?;
        let [schema, key] = desktop.image_key();
        gsettings(&["set", schema, "picture-options", "'none'"])?;
        gsettings(&["reset", schema, key])?;
        Ok(())
    }

    fn gsettings(args: &[&str]) -> Result<String, Failure> {
        let result = Command::new("gsettings").args(args).output();
        let output = result.map_err(|e| Failure::Failed(format!("gsettings: {e}")))?;
        if !output.status.success() {
            let reason = String::from_utf8_lossy(&output.stderr);
            return Err(Failure::Failed(reason.trim().to_owned()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// `gsettings get` が書く、引用符の付いた文字列の中身。
    fn unquote(text: &str) -> String {
        let text = text.trim();
        let mut chars = text.get(1..text.len().max(2) - 1).unwrap_or("").chars();
        let mut out = String::new();
        while let Some(c) = chars.next() {
            out.extend(if c == '\\' { chars.next() } else { Some(c) });
        }
        out
    }

    /// URI の `%` の書き方を元に戻す。
    fn decode(text: &str) -> PathBuf {
        let mut bytes = text.as_bytes().iter();
        let mut out = Vec::new();
        while let Some(&b) = bytes.next() {
            let code = bytes.as_slice().get(..2).filter(|_| b == b'%');
            let code = code.and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok());
            if code.is_some() {
                bytes.nth(1);
            }
            out.push(code.unwrap_or(b));
        }
        OsString::from_vec(out).into()
    }

    fn ask_portal(path: &Path, owner: isize) -> Result<(), Failure> {
        let file = File::open(path).map_err(|e| Failure::Failed(e.to_string()))?;
        Portal::open()?.request("Wallpaper", "SetWallpaperFile", |mut options| {
            options.insert("show-preview", Variant::from(false));
            options.insert("set-on", Variant::from("background"));
            (
                portal::parent_window(owner),
                Fd::from(file.as_fd()),
                options,
            )
        })?;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn desktops_are_found_by_name() {
            assert_eq!(Desktop::named("X-Cinnamon"), Some(Desktop::Cinnamon));
            assert_eq!(Desktop::named("ubuntu:MATE"), Some(Desktop::Mate));
            assert_eq!(Desktop::named("KDE"), None);
        }

        #[test]
        fn settings_are_quoted() {
            let path = Path::new("/a b/猫's.png");
            let [option, file] = Desktop::Cinnamon.settings(path, Placement::Fill);
            assert_eq!(option[1..], ["picture-options", "'zoom'"]);
            assert_eq!(file[2], "'file:///a%20b/%E7%8C%AB%27s.png'");
            let [_, file] = Desktop::Mate.settings(path, Placement::Tile);
            assert_eq!(file[1..], ["picture-filename", r"'/a b/猫\'s.png'"]);
            assert_eq!(unquote(&file[2]), "/a b/猫's.png");
        }

        #[test]
        fn settings_are_read_back() {
            let path = Path::new("/a b/50%/猫's.png");
            let [_, file] = Desktop::Cinnamon.settings(path, Placement::Fill);
            let uri = unquote(&format!("{}\n", file[2]));
            assert_eq!(decode(uri.strip_prefix("file://").unwrap()), path);
            assert_eq!(unquote("\"/a's.png\"\n"), "/a's.png");
            assert_eq!(decode("/50%/%4"), Path::new("/50%/%4"));
            assert_eq!([unquote("''\n"), unquote("")], ["", ""]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_parts_become_white() {
        assert_eq!(on_white([1, 2, 3, 255]), [1, 2, 3]);
        assert_eq!(on_white([1, 2, 3, 0]), [255, 255, 255]);
        assert_eq!(on_white([0, 0, 0, 128]), [127, 127, 127]);
        let image = RgbaImage::from_pixel(3, 2, image::Rgba([9, 9, 9, 0]));
        let png = image::load_from_memory(&encode(&image).unwrap()).unwrap();
        assert_eq!((png.width(), png.height()), (3, 2));
        assert!(png.into_rgb8().iter().all(|c| *c == 255));
    }

    #[test]
    fn files_are_listed_and_compared() {
        let dir = tempfile::tempdir().unwrap();
        let [_, second] = app_info::wallpaper_file_names().map(|n| dir.path().join(n));
        std::fs::write(&second, b"x").unwrap();
        let other = dir.path().join("other.png");
        std::fs::write(&other, b"x").unwrap();
        assert_eq!(
            files(dir.path()).collect::<Vec<_>>(),
            std::slice::from_ref(&second)
        );
        // 窓口が写した画像も、同じ画像とみなす。
        assert!(same(&second, &second) && same(&other, &second));
        std::fs::write(&other, b"y").unwrap();
        assert!(!same(&other, &second) && !same(&dir.path().join("none"), &second));
    }
}
