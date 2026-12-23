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
    Failed(String),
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

pub fn remove_files(dir: &Path) -> std::io::Result<()> {
    files(dir).try_for_each(std::fs::remove_file)
}

/// 壁紙にする。画像は `dir` に置く。時間がかかるので、画面とは別のスレッドで呼ぶこと。
pub fn set(
    image: &RgbaImage,
    dir: &Path,
    placement: Placement,
    owner: isize,
) -> Result<(), Failure> {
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
    result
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
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, DWPOS_TILE,
        DesktopWallpaper, IDesktopWallpaper,
    };
    use windows::core::{HSTRING, PCWSTR, Result};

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
        // SAFETY: このスレッドで COM を使い始め、使い終わってから終える。
        let result = unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .and_then(|()| {
                    let result = change(path, placement);
                    CoUninitialize();
                    result
                })
        };
        result.map_err(|e| Failure::Failed(e.message()))
    }

    /// # Safety
    /// COM を使い始めたスレッドで呼ぶこと。
    unsafe fn change(path: &Path, placement: Placement) -> Result<()> {
        let position = match placement {
            Placement::Center => DWPOS_CENTER,
            Placement::Tile => DWPOS_TILE,
            Placement::Stretch => DWPOS_STRETCH,
            Placement::Fill => DWPOS_FILL,
            Placement::Fit => DWPOS_FIT,
            Placement::Span => DWPOS_SPAN,
        };
        let path = HSTRING::from(path.as_os_str());
        // SAFETY: 呼び出す側が COM を使い始めている。path は呼び出しの間有効。
        unsafe {
            let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
            desktop.SetPosition(position)?;
            // 画面を指定しないので、すべての画面に同じ壁紙を付ける。
            desktop.SetWallpaper(PCWSTR::null(), PCWSTR(path.as_ptr()))
        }
    }
}

#[cfg(not(windows))]
mod os {
    use std::fs::File;
    use std::os::fd::AsFd;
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
            let uri = || format!("file://{}", trash::encode(path.as_os_str()));
            let (schema, key, value) = match self {
                Self::Cinnamon => ("org.cinnamon.desktop.background", "picture-uri", uri()),
                Self::Mate => {
                    let path = path.to_string_lossy().into_owned();
                    ("org.mate.background", "picture-filename", path)
                }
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
        for setting in desktop.settings(path, placement) {
            let result = Command::new("gsettings").arg("set").args(setting).output();
            let output = result.map_err(|e| Failure::Failed(format!("gsettings: {e}")))?;
            if !output.status.success() {
                let reason = String::from_utf8_lossy(&output.stderr);
                return Err(Failure::Failed(reason.trim().to_owned()));
            }
        }
        Ok(())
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
    fn files_are_listed_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let [_, second] = app_info::wallpaper_file_names().map(|n| dir.path().join(n));
        std::fs::write(&second, b"x").unwrap();
        let other = dir.path().join("other.png");
        std::fs::write(&other, b"x").unwrap();
        assert_eq!(files(dir.path()).collect::<Vec<_>>(), [second]);
        remove_files(dir.path()).unwrap();
        assert_eq!(files(dir.path()).count(), 0);
        assert!(other.exists());
    }
}
