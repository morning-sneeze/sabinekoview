//! ファイルの中身を読む口。ディスクに無いもの（クリップボードの画像と、書庫の中のファイル）も、
//! ここから読む。

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};

use crate::archive;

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
    match std::fs::read(path) {
        Err(e) if is_outside(&e) => archive::read(path, u64::MAX),
        result => result,
    }
}

/// 書庫の中のファイルを、ディスクから読もうとしたときのエラーか。
fn is_outside(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        // Windows では、ファイル名に使えない文字が、書庫の中の名前にあることがある。
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::InvalidFilename
    )
}

/// 先頭の `len` バイトまで。書庫の中のファイルでも、なるべく全体をほどかない。
pub fn head(path: &Path, len: u64) -> io::Result<Vec<u8>> {
    match File::open(path) {
        Ok(file) => {
            let mut head = Vec::new();
            file.take(len).read_to_end(&mut head)?;
            Ok(head)
        }
        Err(e) if is_outside(&e) => archive::read(path, len),
        Err(e) => Err(e),
    }
}

/// 少しずつ読むための口。
pub trait Input: BufRead + Seek {}
impl<T: BufRead + Seek> Input for T {}

/// 開く。書庫の中のファイルは、先にすべてメモリに読む。
pub fn open(path: &Path) -> io::Result<Box<dyn Input>> {
    match File::open(path) {
        Ok(file) => Ok(Box::new(BufReader::new(file))),
        Err(e) if is_outside(&e) => Ok(Box::new(Cursor::new(archive::read(path, u64::MAX)?))),
        Err(e) => Err(e),
    }
}

/// 更新日時と大きさ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

pub fn metadata(path: &Path) -> io::Result<Meta> {
    match std::fs::metadata(path) {
        Ok(meta) => Ok(Meta {
            modified: meta.modified().ok(),
            len: meta.len(),
        }),
        Err(e) if is_outside(&e) => archive::member(path).map(|m| Meta {
            modified: m.modified,
            len: m.len,
        }),
        Err(e) => Err(e),
    }
}

/// ファイルがあるか。書庫の中のファイルなら、書庫を開いて確かめる。
pub fn is_file(path: &Path) -> bool {
    path.is_file() || archive::member(path).is_ok()
}

/// ディスクにあるか。書庫の中のファイルなら、書庫があるか（書庫は開かない）。
pub fn is_on_disk(path: &Path) -> bool {
    path.is_file() || archive::container(path).is_some()
}

/// ディスクの上のフォルダー。書庫の中のファイルなら、書庫のあるフォルダー。
pub fn folder(path: &Path) -> &Path {
    let file = archive::container(path).and_then(|c| path.ancestors().find(|p| *p == c));
    file.unwrap_or(path).parent().unwrap_or(Path::new(""))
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
