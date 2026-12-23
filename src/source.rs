//! ファイルの中身を読む口。ディスクに無いもの（クリップボードの画像と、書庫の中のファイル）も、
//! ここから読む。

use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ImageEncoder, RgbaImage};

use crate::archive;

/// ファイルになっていない画像（PNG にしたもの）。クリップボードのものは、読み込みの係が最初に読むときに入れる。
type Slot = Arc<OnceLock<Result<Vec<u8>, String>>>;
static UNSAVED: Mutex<Vec<(PathBuf, Slot)>> = Mutex::new(Vec::new());

/// クリップボードの画像を開くための名前を決める。`name` は画面に出す名前。
pub fn clipboard_path(name: &str) -> PathBuf {
    add_unsaved(name, Slot::default())
}

/// ファイルになっていない画像を覚えて、それを開くための名前を返す。
pub fn unsaved_path(name: &str, image: &RgbaImage) -> Result<PathBuf, String> {
    let png = encode(
        image.width() as usize,
        image.height() as usize,
        image.as_raw(),
    )?;
    Ok(add_unsaved(name, Arc::new(OnceLock::from(Ok(png)))))
}

/// 開くファイルのパスは必ず完全なパスなので、番号で始まるこれとは重ならない。
fn add_unsaved(name: &str, slot: Slot) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    // 番号を付けて、同じ名前の別の画像と見分ける。
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = name.replace(['/', '\\', ':'], "_");
    let path = Path::new(&id.to_string()).join(name);
    UNSAVED.lock().unwrap().push((path.clone(), slot));
    path
}

/// ディスクのファイルでなく、クリップボードから読んだり新しく作ったりした画像か。
pub fn is_unsaved(path: &Path) -> bool {
    !path.is_absolute() && UNSAVED.lock().unwrap().iter().any(|(p, _)| p == path)
}

/// ファイルになっていない画像のうち、`path` のほかは忘れる。
pub fn keep_unsaved(path: Option<&Path>) {
    let mut unsaved = UNSAVED.lock().unwrap();
    unsaved.retain(|(p, _)| Some(p.as_path()) == path);
}

pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    let slot = {
        let unsaved = UNSAVED.lock().unwrap();
        unsaved.iter().find(|(p, _)| p == path).map(|u| u.1.clone())
    };
    if let Some(slot) = slot {
        let png = slot.get_or_init(|| {
            let image = read_clipboard()?;
            encode(image.width, image.height, &image.bytes)
        });
        return png.clone().map_err(io::Error::other);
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

/// 入れた画像をほかのアプリに渡すための口。Linux では、これを閉じると渡せなくなることがある。
static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

/// 画像をクリップボードに入れる。
pub fn copy_image(image: &RgbaImage) -> Result<(), String> {
    let data = arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: image.as_raw().into(),
    };
    let mut clipboard = CLIPBOARD.lock().unwrap();
    let mut open = match clipboard.take() {
        Some(open) => open,
        None => arboard::Clipboard::new().map_err(|e| e.to_string())?,
    };
    let result = open.set_image(data).map_err(|e| e.to_string());
    *clipboard = Some(open);
    result
}

/// 終わる前に呼ぶ。入れた画像を、OS のクリップボードの管理に引き渡す。
pub fn release_clipboard() {
    if let Ok(mut clipboard) = CLIPBOARD.try_lock() {
        *clipboard = None;
    }
}

fn read_clipboard() -> Result<arboard::ImageData<'static>, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let mut image = clipboard.get_image().map_err(|e| e.to_string())?;
    fix_alpha(image.bytes.to_mut());
    Ok(image)
}

/// クリップボードの画像。
pub fn clipboard_image() -> Result<RgbaImage, String> {
    let image = read_clipboard()?;
    let (width, height) = (image.width as u32, image.height as u32);
    let pixels = image.bytes.into_owned();
    RgbaImage::from_raw(width, height, pixels).ok_or_else(|| "unexpected image size".to_owned())
}

/// 透明度を使わないアプリは、どの画素も 0 のままにしていることがある。そのときは不透明とみなす。
fn fix_alpha(rgba: &mut [u8]) {
    let pixels = rgba.as_chunks_mut::<4>().0;
    if pixels.iter().all(|p| p[3] == 0) {
        pixels.iter_mut().for_each(|p| p[3] = 255);
    }
}

fn encode(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            rgba,
            width as u32,
            height as u32,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_is_kept_unless_it_is_all_zero() {
        let fixed = |rgba: &[u8]| {
            let mut rgba = rgba.to_vec();
            fix_alpha(&mut rgba);
            rgba
        };
        let half = [10, 20, 30, 128, 1, 2, 3, 0];
        assert_eq!(fixed(&half), half);
        assert_eq!(
            fixed(&[10, 20, 30, 0, 1, 2, 3, 0]),
            [10, 20, 30, 255, 1, 2, 3, 255]
        );
    }

    #[test]
    fn unsaved_images_can_be_read_until_forgotten() {
        let image = RgbaImage::from_fn(5, 4, |x, y| image::Rgba([x as u8, y as u8, 7, 0]));
        let path = unsaved_path("a/b:c", &image).unwrap();
        assert_eq!(path.file_name().unwrap(), "a_b_c");
        let other = clipboard_path("a/b:c");
        assert_ne!(path, other, "同じ名前でも別の画像");
        assert!(is_unsaved(&path) && is_unsaved(&other));
        assert!(!is_unsaved(Path::new("/a/a_b_c")));
        let png = read(&path).unwrap();
        // 全部が透明な画像も、そのまま残る。
        assert_eq!(image::load_from_memory(&png).unwrap().into_rgba8(), image);
        keep_unsaved(Some(&other));
        assert!(!is_unsaved(&path) && is_unsaved(&other));
        assert!(read(&path).is_err());
    }
}
