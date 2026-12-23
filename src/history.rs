//! 最近開いたファイルの履歴（シート No.44）。直接開いたファイルと、ほかの場所へ移る前や終わるときに
//! 見ていたファイルを覚える。送っただけの画像と、読み込めなかったファイルは入れない。

use std::path::{Path, PathBuf};

use crate::{archive, source};

/// 覚えるファイルの数。
const MAX_FILES: usize = 20;

/// `file` を、履歴の先頭に入れる（もうあれば、先頭に移す）。
/// `archive` の中のファイルなら、その書庫の分は、最後に見ていた1つだけを残す。
pub fn remember(history: &mut Vec<PathBuf>, file: &Path, archive: Option<&Path>) {
    history.retain(|p| p != file && !archive.is_some_and(|a| p.starts_with(a)));
    history.insert(0, file.to_path_buf());
    history.truncate(MAX_FILES);
}

/// このアプリで名前を変えたファイルを、履歴でも直す。
pub fn rename(history: &mut [PathBuf], old: &Path, new: &Path) {
    for p in history.iter_mut().filter(|p| *p == old) {
        *p = new.to_path_buf();
    }
}

/// 今の一覧で、履歴に入れるファイルを決めるための覚え。一覧を替えるたびに、新しくする。
#[derive(Default)]
pub struct Visit {
    /// 直接開いたファイル。画像が出るまで、履歴に入れるのを待っている。
    opened: Option<PathBuf>,
    /// 最後に画像を出せたファイル。
    shown: Option<PathBuf>,
}

impl Visit {
    pub fn open(path: &Path) -> Self {
        Self {
            opened: Some(path.to_path_buf()),
            shown: None,
        }
    }

    /// `path` の画像を出した。直接開いたものがこれで開けたことになるなら true（履歴に入れる）。
    /// 書庫は、どれか1つでも出せれば開けたことにする。
    pub fn show(&mut self, path: &Path, in_archive: bool) -> bool {
        self.shown = Some(path.to_path_buf());
        let opened = self.opened.take_if(|p| in_archive || p == path);
        opened.is_some()
    }

    pub fn rename(&mut self, old: &Path, new: &Path) {
        for p in [&mut self.opened, &mut self.shown].into_iter().flatten() {
            if p == old {
                *p = new.to_path_buf();
            }
        }
    }

    pub fn shown(&self) -> Option<&Path> {
        self.shown.as_deref()
    }
}

/// メニューに出すファイル名。書庫の中のファイルなら「書庫 › ファイル」。
pub fn name(file: &Path) -> String {
    let name = |p: &Path| {
        let name = p.file_name().unwrap_or(p.as_os_str());
        name.to_string_lossy().into_owned()
    };
    match archive::guess_container(file) {
        Some(archive) => format!("{} › {}", name(archive), name(file)),
        None => name(file),
    }
}

/// `name` が長ければ真ん中を省く（番号や拡張子の付く終わりは残す）。
pub fn short_name(file: &Path, max_chars: usize) -> String {
    short(&name(file), max_chars)
}

pub fn short(name: &str, max_chars: usize) -> String {
    let name: Vec<char> = name.chars().collect();
    if name.len() <= max_chars {
        return name.into_iter().collect();
    }
    let head = max_chars / 2;
    let tail = &name[name.len() - (max_chars - head - 1)..];
    name[..head]
        .iter()
        .chain(['…'].iter())
        .chain(tail)
        .collect()
}

/// 覚えていたファイルを開く場所。ファイルが無くなっていれば、フォルダー（先頭のファイルを開く）。
/// 書庫の中のファイルなら、書庫があるかだけを見る（中に無ければ、開いたときに先頭を選ぶ）。
/// フォルダーも無ければ None。
pub fn existing(file: &Path) -> Option<PathBuf> {
    if source::is_on_disk(file) {
        return Some(file.to_path_buf());
    }
    file.parent().filter(|d| d.is_dir()).map(Path::to_path_buf)
}

/// メニューに出すための、長いパスの真ん中を省いた形（C:\…\親\フォルダー）。
pub fn shorten(dir: &Path, max_chars: usize) -> String {
    let full = dir.display().to_string();
    if full.chars().count() <= max_chars {
        return full;
    }
    let sep = std::path::MAIN_SEPARATOR;
    let parts: Vec<_> = dir.iter().map(|p| p.to_string_lossy()).collect();
    let root: PathBuf = dir
        .components()
        .take_while(|c| !matches!(c, std::path::Component::Normal(_)))
        .collect();
    let mut tail = parts.last().map(|p| p.to_string()).unwrap_or_default();
    for p in parts.iter().rev().skip(1) {
        let longer = format!("{p}{sep}{tail}");
        if longer.chars().count() + root.as_os_str().len() + 2 > max_chars {
            break;
        }
        tail = longer;
    }
    format!("{}…{sep}{tail}", root.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_recent_files_once() {
        let mut h = Vec::new();
        for f in ["/a/1.png", "/b/1.png", "/a/2.png", "/a/1.png"] {
            remember(&mut h, Path::new(f), None);
        }
        assert_eq!(h, ["/a/1.png", "/a/2.png", "/b/1.png"].map(PathBuf::from));
        rename(&mut h, Path::new("/a/2.png"), Path::new("/a/3.png"));
        assert_eq!(h[1], PathBuf::from("/a/3.png"));
        for i in 0..30 {
            remember(&mut h, &PathBuf::from(format!("/d{i}/x.png")), None);
        }
        assert_eq!(h.len(), MAX_FILES);
        assert_eq!(h[0], PathBuf::from("/d29/x.png"));
    }

    #[test]
    fn waits_until_an_image_is_shown() {
        let [a, b, c] = ["/a/1.png", "/a/2.png", "/a/3.png"].map(Path::new);
        // 読めなかったファイルから、読めるファイルに送った：開いたことにはしない。
        let mut visit = Visit::open(a);
        assert_eq!(visit.shown(), None);
        assert!(!visit.show(b, false));
        assert_eq!(visit.shown(), Some(b));
        // 名前を変えても、続きとして扱う。入れるのは1回だけ。
        let mut visit = Visit::open(a);
        visit.rename(a, c);
        assert!(visit.show(c, false));
        assert!(!visit.show(c, false));
        visit.rename(c, a);
        assert_eq!(visit.shown(), Some(a));
        // 書庫は、先頭が読めなくても、ほかの画像が出れば開けたことにする。
        let mut visit = Visit::open(Path::new("/a/book.zip"));
        assert!(visit.show(Path::new("/a/book.zip/2.png"), true));
    }

    #[test]
    fn long_names_keep_both_ends() {
        assert_eq!(short_name(Path::new("/a/写真.png"), 10), "写真.png");
        let long = Path::new("/a/とても長い名前の写真_0123.png");
        assert_eq!(short_name(long, 13), "とても長い名…23.png");
    }

    #[test]
    fn falls_back_to_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.png");
        assert_eq!(existing(&file).as_deref(), Some(dir.path()));
        std::fs::write(&file, b"").unwrap();
        assert_eq!(existing(&file).as_deref(), Some(file.as_path()));
        assert_eq!(existing(&dir.path().join("no/a.png")), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn shortens_the_middle() {
        assert_eq!(shorten(Path::new("/a/b"), 20), "/a/b");
        let long = Path::new("/home/someone/pictures/2026/trip");
        assert_eq!(shorten(long, 16), "/…/2026/trip");
        assert_eq!(shorten(long, 5), "/…/trip");
    }

    #[cfg(windows)]
    #[test]
    fn shortens_the_middle() {
        let long = Path::new(r"C:\Users\someone\pictures\2026\trip");
        assert_eq!(shorten(long, 18), r"C:\…\2026\trip");
    }
}
