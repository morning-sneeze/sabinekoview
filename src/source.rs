//! ファイルの中身を読む口。ディスクに無いもの（クリップボードの画像）も、ここから読む。

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};

/// クリップボードの画像の名前。
static CLIPBOARD_NAME: OnceLock<PathBuf> = OnceLock::new();
/// 読んだクリップボードの画像（PNG にしたもの）。読み込みの係が、最初に読むときに入れる。
static CLIPBOARD: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();

/// クリップボードの画像を開くための名前を決める。`name` は画面に出す名前。
pub fn clipboard_path(name: &str) -> PathBuf {
    CLIPBOARD_NAME.get_or_init(|| PathBuf::from(name)).clone()
}

/// ディスクのファイルでなく、クリップボードから読んだ画像か。
/// 開くファイルのパスは必ず完全なパスなので、名前だけのこれとは重ならない。
pub fn is_clipboard(path: &Path) -> bool {
    CLIPBOARD_NAME.get().is_some_and(|p| p == path)
}

pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    if is_clipboard(path) {
        return clipboard().clone().map_err(io::Error::other);
    }
    std::fs::read(path)
}

fn clipboard() -> &'static Result<Vec<u8>, String> {
    CLIPBOARD.get_or_init(|| {
        let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        let image = clipboard.get_image().map_err(|e| e.to_string())?;
        encode(image.width, image.height, image.bytes.into_owned())
    })
}

fn encode(width: usize, height: usize, mut rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    // 透明度を使わないアプリは、どの画素も 0 のままにしていることがある。そのときは不透明とみなす。
    if rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        rgba.as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p[3] = 255);
    }
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            &rgba,
            width as u32,
            height as u32,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    Ok(png)
}

/// 起動時の指定：クリップボードの画像を開く、多重起動しない設定でも別に起動する（MassiGra と同じ）。
pub const OPTION_CLIPBOARD: &str = "/getclip";
pub const OPTION_NEW_WINDOW: &str = "/newwnd";

/// もう1つ起動して、クリップボードの画像を開く。
pub fn open_clipboard_window() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let args = [OPTION_NEW_WINDOW, OPTION_CLIPBOARD].map(OsStr::new);
    crate::os_open::spawn(&exe, &args, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_is_kept_unless_it_is_all_zero() {
        let pixels = |rgba: &[u8]| {
            let png = encode(2, 1, rgba.to_vec()).unwrap();
            let image = image::load_from_memory(&png).unwrap();
            image.into_rgba8().into_raw()
        };
        let half = [10, 20, 30, 128, 1, 2, 3, 0];
        assert_eq!(pixels(&half), half);
        assert_eq!(
            pixels(&[10, 20, 30, 0, 1, 2, 3, 0]),
            [10, 20, 30, 255, 1, 2, 3, 255]
        );
    }

    #[test]
    fn only_the_given_name_is_the_clipboard() {
        let path = clipboard_path("clip");
        assert!(is_clipboard(&path));
        assert!(!is_clipboard(Path::new("/a/clip")));
    }
}
