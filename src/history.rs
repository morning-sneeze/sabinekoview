//! 最近開いたフォルダーの履歴（シート No.44）。フォルダーごとに、最後に開いていたファイルを覚える。

use std::path::{Path, PathBuf};

/// 覚えるフォルダーの数。
const MAX_FOLDERS: usize = 20;

/// `file` のフォルダーを、履歴の先頭に入れる（もうあれば、先頭に移してファイルを入れ替える）。
pub fn remember(history: &mut Vec<PathBuf>, file: &Path) {
    let Some(dir) = file.parent() else { return };
    history.retain(|p| p.parent() != Some(dir));
    history.insert(0, file.to_path_buf());
    history.truncate(MAX_FOLDERS);
}

/// 覚えていたファイルを開く場所。ファイルが無くなっていれば、フォルダー（先頭のファイルを開く）。
/// フォルダーも無ければ None。
pub fn existing(file: &Path) -> Option<PathBuf> {
    if file.is_file() {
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
    fn keeps_one_file_per_folder() {
        let mut h = Vec::new();
        for f in ["/a/1.png", "/b/1.png", "/a/2.png"] {
            remember(&mut h, Path::new(f));
        }
        assert_eq!(h, [PathBuf::from("/a/2.png"), PathBuf::from("/b/1.png")]);
        for i in 0..30 {
            remember(&mut h, &PathBuf::from(format!("/d{i}/x.png")));
        }
        assert_eq!(h.len(), MAX_FOLDERS);
        assert_eq!(h[0], PathBuf::from("/d29/x.png"));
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
