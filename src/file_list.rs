//! フォルダー内の画像ファイルの一覧と並び順。

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// 段階1で読める形式の拡張子（小文字）。
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "bmp", "dib", "gif", "jpg", "jpeg", "jpe", "jfif", "png", "apng", "webp",
];

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// 名前の自然順の比較（数字の並びは数として比べ、英字の大文字小文字は区別しない）。
/// 段階2で、WindowsはStrCmpLogicalW（エクスプローラーと同じ並び）に置き換える予定。
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let na = take_digits(&mut ai);
                let nb = take_digits(&mut bi);
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let ord = ta
                    .len()
                    .cmp(&tb.len())
                    .then_with(|| ta.cmp(tb))
                    .then_with(|| na.len().cmp(&nb.len()));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(ca), Some(cb)) => {
                let la = ca.to_lowercase();
                let lb = cb.to_lowercase();
                let ord = la.cmp(lb);
                if ord != Ordering::Equal {
                    return ord;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

fn take_digits(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied() {
        if !c.is_ascii_digit() {
            break;
        }
        s.push(c);
        it.next();
    }
    s
}

/// フォルダー内の画像ファイルを自然順で並べて返す。
pub fn list_images(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|p| is_image_path(p))
        .collect();
    files.sort_by(|a, b| {
        natural_cmp(
            &a.file_name().unwrap_or_default().to_string_lossy(),
            &b.file_name().unwrap_or_default().to_string_lossy(),
        )
    });
    Ok(files)
}

/// 表示中のフォルダーと、その中での位置。
#[derive(Debug, Default, Clone)]
pub struct FileList {
    pub files: Vec<PathBuf>,
    pub index: Option<usize>,
}

impl FileList {
    /// ファイルかフォルダーを受け取り、そのフォルダーの一覧を作る。
    /// フォルダーを渡した場合は先頭のファイルを選ぶ。
    pub fn open(path: &Path) -> std::io::Result<Self> {
        let (dir, target) = if path.is_dir() {
            (path.to_path_buf(), None)
        } else {
            (
                path.parent().map(Path::to_path_buf).unwrap_or_default(),
                Some(path),
            )
        };
        let dir = if dir.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            dir
        };
        let mut files = list_images(&dir)?;
        let index = match target {
            Some(t) => match files.iter().position(|f| same_file(f, t)) {
                Some(i) => Some(i),
                None => {
                    // 拡張子が一覧の対象外でも、指定されたファイルは開いてみる。
                    files.insert(0, t.to_path_buf());
                    Some(0)
                }
            },
            None if files.is_empty() => None,
            None => Some(0),
        };
        Ok(Self { files, index })
    }

    pub fn current(&self) -> Option<&Path> {
        self.index
            .and_then(|i| self.files.get(i))
            .map(PathBuf::as_path)
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// 位置を `delta` だけ動かす。端で止まる。動いたら true。
    pub fn step(&mut self, delta: isize) -> bool {
        let Some(i) = self.index else { return false };
        let n = self.files.len() as isize;
        let j = (i as isize + delta).clamp(0, n - 1) as usize;
        let moved = j != i;
        self.index = Some(j);
        moved
    }

    pub fn go_first(&mut self) -> bool {
        self.go_to(0)
    }

    pub fn go_last(&mut self) -> bool {
        self.go_to(self.files.len().saturating_sub(1))
    }

    fn go_to(&mut self, j: usize) -> bool {
        if self.files.is_empty() || self.index == Some(j) {
            return false;
        }
        self.index = Some(j);
        true
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec![
            "img10.png",
            "img2.png",
            "IMG1.png",
            "img02.png",
            "a.png",
            "img1b.png",
        ];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            vec![
                "a.png",
                "IMG1.png",
                "img1b.png",
                "img2.png",
                "img02.png",
                "img10.png"
            ]
        );
    }

    #[test]
    fn natural_order_japanese_and_big_numbers() {
        assert_eq!(natural_cmp("第2話", "第10話"), Ordering::Less);
        assert_eq!(
            natural_cmp("x99999999999999999999999", "x100000000000000000000000"),
            Ordering::Less
        );
        assert_eq!(natural_cmp("a", "a"), Ordering::Equal);
    }

    #[test]
    fn extensions() {
        assert!(is_image_path(Path::new("a.JPG")));
        assert!(is_image_path(Path::new("dir/b.webp")));
        assert!(!is_image_path(Path::new("c.txt")));
        assert!(!is_image_path(Path::new("noext")));
    }

    #[test]
    fn open_and_step() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["3.png", "1.png", "10.png", "2.jpg", "note.txt"] {
            std::fs::write(dir.path().join(n), b"").unwrap();
        }
        std::fs::create_dir(dir.path().join("sub.png")).unwrap();

        let mut list = FileList::open(&dir.path().join("2.jpg")).unwrap();
        let names: Vec<_> = list
            .files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["1.png", "2.jpg", "3.png", "10.png"]);
        assert_eq!(list.index, Some(1));

        assert!(list.step(1));
        assert!(list.current().unwrap().ends_with("3.png"));
        assert!(list.go_last());
        assert!(!list.step(1), "stops at the end");
        assert!(list.go_first());
        assert!(!list.step(-1), "stops at the start");

        let from_dir = FileList::open(dir.path()).unwrap();
        assert_eq!(from_dir.index, Some(0));
    }

    #[test]
    fn open_unlisted_extension_keeps_file() {
        let dir = tempfile::tempdir().unwrap();
        let odd = dir.path().join("pic.dat");
        std::fs::write(&odd, b"").unwrap();
        std::fs::write(dir.path().join("a.png"), b"").unwrap();
        let list = FileList::open(&odd).unwrap();
        assert_eq!(list.current(), Some(odd.as_path()));
        assert_eq!(list.len(), 2);
    }
}
