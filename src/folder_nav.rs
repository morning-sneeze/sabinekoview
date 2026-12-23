//! 前・次のフォルダー、隣のフォルダー、親フォルダーを探す（シート No.80）。
//!
//! 「前・次のフォルダー」は、フォルダーの木を上から順にたどり、画像の無いものを飛ばす。
//! 画像が見つかるまで広く調べることがあるので、専用のスレッドで行い、途中でやめられるようにする。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use crate::archive;
use crate::file_list::{self, FileList, ListRules};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderMove {
    /// 木をたどった次・前の、画像のあるフォルダー。
    Next,
    Prev,
    /// 同じ階層の次・前のフォルダー（画像が無くても）。
    NextSibling,
    PrevSibling,
    /// 親フォルダー（画像が無くても）。
    Parent,
}

/// 探している最中のもの。捨てると探すのをやめる。
pub struct Search {
    rx: Receiver<Option<FileList>>,
    cancel: Arc<AtomicBool>,
}

impl Search {
    /// `from` から探し始める。見つけたフォルダーの `at_last` 側の端のファイルを選ぶ。
    /// `within` があれば、そのフォルダーと下だけを探す。`notify_ui` は、終わったときに呼ぶ。
    pub fn start(
        from: PathBuf,
        folder_move: FolderMove,
        rules: ListRules,
        at_last: bool,
        within: Option<PathBuf>,
        notify_ui: impl FnOnce() + Send + 'static,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let mut walker = Walker::new(rules.clone(), &stop);
            walker.within = within;
            let list = walker
                .find(&from, folder_move)
                .and_then(|dir| match FileList::open(&dir, &rules) {
                    // 開けない書庫で止まらずに、その先の隣へも移れるようにする。
                    Err(_) if dir.is_file() => Some(FileList::unreadable_archive(dir)),
                    list => list.ok(),
                })
                .map(|mut list| {
                    if at_last {
                        list.go_last();
                    }
                    list
                });
            let _ = tx.send(list);
            notify_ui();
        });
        Self { rx, cancel }
    }

    /// 終わっていれば結果を返す（見つからなければ Some(None)）。
    pub fn try_finish(&self) -> Option<Option<FileList>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// 調べたフォルダーの中身。
#[derive(Default)]
struct Folder {
    /// 下のフォルダー、その後に書庫（それぞれ名前順）。エクスプローラーなどの並びに合わせる。
    children: Vec<PathBuf>,
    /// `children` のうち、フォルダーの数。
    folders: usize,
    has_images: bool,
}

/// 覚えておくフォルダーの数の上限（ドライブ全体を調べても、メモリを使いすぎないように）。
const MAX_CACHED: usize = 512;

struct Walker<'a> {
    rules: ListRules,
    cancel: &'a AtomicBool,
    cache: HashMap<PathBuf, Arc<Folder>>,
    /// ここより外には出ない。
    within: Option<PathBuf>,
}

impl<'a> Walker<'a> {
    fn new(rules: ListRules, cancel: &'a AtomicBool) -> Self {
        Self {
            rules,
            cancel,
            cache: HashMap::new(),
            within: None,
        }
    }

    fn find(&mut self, from: &Path, folder_move: FolderMove) -> Option<PathBuf> {
        match folder_move {
            FolderMove::Parent => from.parent().map(Path::to_path_buf),
            FolderMove::NextSibling => self.sibling(from, true),
            FolderMove::PrevSibling => self.sibling(from, false),
            FolderMove::Next | FolderMove::Prev => {
                let mut dir = from.to_path_buf();
                loop {
                    dir = if folder_move == FolderMove::Next {
                        self.next(&dir)?
                    } else {
                        self.prev(&dir)?
                    };
                    if self.cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    if self.within.as_ref().is_some_and(|w| !dir.starts_with(w)) {
                        return None;
                    }
                    if self.read(&dir).has_images {
                        return Some(dir);
                    }
                }
            }
        }
    }

    /// 木を上から順にたどった次：下の最初のフォルダー、無ければ、次の隣（自分か、上のほうの）。
    fn next(&mut self, dir: &Path) -> Option<PathBuf> {
        if let Some(child) = self.read(dir).children.first() {
            return Some(child.clone());
        }
        dir.ancestors().find_map(|d| self.sibling(d, true))
    }

    /// `next` の逆：前の隣の、一番下の最後のフォルダー。隣が無ければ親。
    fn prev(&mut self, dir: &Path) -> Option<PathBuf> {
        let Some(mut found) = self.sibling(dir, false) else {
            return dir.parent().map(Path::to_path_buf);
        };
        while let Some(last) = self.read(&found).children.last().cloned() {
            if self.cancel.load(Ordering::Relaxed) {
                return None;
            }
            found = last;
        }
        Some(found)
    }

    fn sibling(&mut self, dir: &Path, forward: bool) -> Option<PathBuf> {
        let parent = self.read(dir.parent()?);
        let (folders, archives) = parent.children.split_at(parent.folders);
        // もう無くなっていれば、名前で見分ける。
        let is_archive = dir.is_file() || (!dir.is_dir() && archive::is_archive_path(dir));
        let same_kind = if is_archive { archives } else { folders };
        // 自分が一覧に無くても（隠しフォルダーなど）、名前の順で前後を決める。
        let order = |p: &PathBuf| file_list::cmp_names(p, dir, &self.rules);
        let found = if forward {
            let next = same_kind.iter().find(|p| order(p).is_gt());
            next.or_else(|| archives.first().filter(|_| !is_archive))
        } else {
            let prev = same_kind.iter().rfind(|p| order(p).is_lt());
            prev.or_else(|| folders.last().filter(|_| is_archive))
        };
        found.cloned()
    }

    fn read(&mut self, dir: &Path) -> Arc<Folder> {
        if let Some(folder) = self.cache.get(dir) {
            return folder.clone();
        }
        // 読めないフォルダー（権限が無いなど）は、空とみなして飛ばす。
        let folder = Arc::new(self.read_uncached(dir).unwrap_or_default());
        if self.cache.len() >= MAX_CACHED {
            self.cache.clear();
        }
        self.cache.insert(dir.to_path_buf(), folder.clone());
        folder
    }

    fn read_uncached(&self, dir: &Path) -> std::io::Result<Folder> {
        let mut folder = Folder::default();
        let mut archives = Vec::new();
        // Linux の、ファイルではないもの（カーネルの情報など）が並ぶ場所には入らない。
        if cfg!(target_os = "linux")
            && ["/proc", "/sys", "/dev"]
                .iter()
                .any(|p| dir == Path::new(p))
        {
            return Ok(folder);
        }
        if dir.is_file() {
            let archive = archive::open(dir)?;
            let mut members = archive.members().iter();
            folder.has_images = members.any(|m| file_list::is_member_listed(m, &self.rules));
            return Ok(folder);
        }
        for e in std::fs::read_dir(dir)?.filter_map(Result::ok) {
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
            // シンボリックリンクのフォルダーには入らない（ぐるぐる回らないように）。
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if file_list::is_allowed(&e, &self.rules) {
                    folder.children.push(e.path());
                }
            } else if archive::is_archive_path(&e.path()) {
                // 書庫も、画像の入ったフォルダーとしてたどる。
                if file_list::is_allowed(&e, &self.rules) && e.path().is_file() {
                    archives.push(e.path());
                }
            } else if !folder.has_images {
                folder.has_images = file_list::is_listed(&e, &self.rules);
            }
        }
        file_list::sort_by_name(&mut folder.children, &self.rules);
        file_list::sort_by_name(&mut archives, &self.rules);
        folder.folders = folder.children.len();
        folder.children.append(&mut archives);
        Ok(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a/ (画像) a/x/ (画像) a/y/ (空) b/ (空) b/z/ (画像) c10/ (画像) c2/ (空) .h/ (画像)
    fn tree() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for d in ["a/x", "a/y", "b/z", "c10", "c2", ".h"] {
            std::fs::create_dir_all(root.path().join(d)).unwrap();
        }
        for f in [
            "a/1.png",
            "a/2.png",
            "a/x/1.png",
            "b/z/1.png",
            "c10/1.png",
            "b/t.txt",
        ] {
            std::fs::write(root.path().join(f), b"").unwrap();
        }
        std::fs::write(root.path().join(".h/1.png"), b"").unwrap();
        root
    }

    #[test]
    fn walks_the_tree() {
        let root = tree();
        let cancel = AtomicBool::new(false);
        let mut w = Walker::new(ListRules::default(), &cancel);
        let mut go = |from: &str, m| {
            let found = w.find(&root.path().join(from), m)?;
            let rest = found.strip_prefix(root.path()).ok()?;
            Some(rest.to_string_lossy().replace('\\', "/"))
        };
        let is = |s: &str| Some(s.to_owned());
        assert_eq!(go("a", FolderMove::Next), is("a/x"));
        assert_eq!(go("a/x", FolderMove::Next), is("b/z"));
        assert_eq!(go("b/z", FolderMove::Next), is("c10"));
        assert_eq!(go("c10", FolderMove::Prev), is("b/z"));
        assert_eq!(go("b/z", FolderMove::Prev), is("a/x"));
        assert_eq!(go("a/x", FolderMove::Prev), is("a"));
        // 隣は、画像が無くても飛ばさない。数字は数として並べる。
        assert_eq!(go("a", FolderMove::NextSibling), is("b"));
        assert_eq!(go("b", FolderMove::NextSibling), is("c2"));
        assert_eq!(go("c2", FolderMove::NextSibling), is("c10"));
        assert_eq!(go("c10", FolderMove::NextSibling), None);
        assert_eq!(go("a/y", FolderMove::PrevSibling), is("a/x"));
        assert_eq!(go("b/z", FolderMove::Parent), is("b"));
    }

    #[test]
    fn stays_within_a_folder() {
        let root = tree();
        let cancel = AtomicBool::new(false);
        let mut w = Walker::new(ListRules::default(), &cancel);
        w.within = Some(root.path().join("a"));
        let a = root.path().join("a");
        assert_eq!(w.find(&a, FolderMove::Next), Some(a.join("x")));
        assert_eq!(w.find(&a.join("x"), FolderMove::Next), None);
    }

    #[test]
    fn opens_the_chosen_end() {
        let root = tree();
        let (tx, rx) = channel();
        let search = Search::start(
            root.path().join("a/x"),
            FolderMove::Prev,
            ListRules::default(),
            true,
            None,
            move || tx.send(()).unwrap(),
        );
        rx.recv().unwrap();
        let list = search.try_finish().unwrap().unwrap();
        assert!(list.current().unwrap().ends_with("a/2.png"));
    }

    #[test]
    fn archives_are_like_folders() {
        let root = tempfile::tempdir().unwrap();
        let path = |n: &str| root.path().join(n);
        for dir in ["a", "z", "z/y"] {
            std::fs::create_dir(path(dir)).unwrap();
        }
        std::fs::write(path("z/1.png"), b"").unwrap();
        for (name, file) in [("b.zip", "1/1.png"), ("c.zip", "1.txt"), ("e.cbz", "1.png")] {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(path(name)).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(file, options).unwrap();
            zip.finish().unwrap();
        }
        std::fs::write(path("d.7z"), b"broken").unwrap();
        let cancel = AtomicBool::new(false);
        let mut w = Walker::new(ListRules::default(), &cancel);
        let mut go = |from: &str, m| w.find(&path(from), m);
        // フォルダーが先で、その後に書庫。名前の順では後ろのフォルダーも、書庫より前にある。
        assert_eq!(go("a", FolderMove::Next), Some(path("z")));
        assert_eq!(go("z", FolderMove::Next), Some(path("b.zip")));
        assert_eq!(go("b.zip", FolderMove::Prev), Some(path("z")));
        assert_eq!(go("z", FolderMove::NextSibling), Some(path("b.zip")));
        assert_eq!(go("b.zip", FolderMove::PrevSibling), Some(path("z")));
        assert_eq!(go("a", FolderMove::PrevSibling), None);
        assert_eq!(go("d.7z", FolderMove::NextSibling), Some(path("e.cbz")));
        assert_eq!(go("e.cbz", FolderMove::NextSibling), None);
        assert_eq!(go("b.zip", FolderMove::Next), Some(path("e.cbz")));
        assert_eq!(go("e.cbz", FolderMove::Prev), Some(path("b.zip")));
        assert_eq!(go("b.zip", FolderMove::NextSibling), Some(path("c.zip")));
        assert_eq!(go("c.zip", FolderMove::NextSibling), Some(path("d.7z")));
        assert_eq!(go("b.zip", FolderMove::Parent), Some(root.path().into()));
    }
}
