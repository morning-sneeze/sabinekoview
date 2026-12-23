//! 表示中のフォルダーを見張り、変わったら一覧を読み直す（シート No.83・No.208）。
//!
//! 見張りも、一覧の読み直しと並べ替えも、専用のスレッドで行う。ファイルが続けて増えるときは、
//! 落ち着くまでまとめてから1回だけ読み直す。

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use notify::event::{EventKind, ModifyKind, RenameMode};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use crate::file_list::{self, Entry, ListRules, is_image_path};

/// 最後の変化から読み直すまでの時間と、変化が続くときに待つ上限。
const QUIET: Duration = Duration::from_millis(250);
const MAX_WAIT: Duration = Duration::from_secs(2);

/// どのフォルダーを、どんな条件で見るか。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub dir: PathBuf,
    pub rules: ListRules,
    /// 変化を見張る。false なら、頼まれたときだけ読み直す。
    pub watch: bool,
}

/// 読み直した結果。
pub struct Scan {
    pub target: Target,
    pub entries: std::io::Result<Vec<Entry>>,
    /// 前に読んだときから変わった名前（古い順に、前と後）。
    pub renames: Vec<(PathBuf, PathBuf)>,
    /// 中身が変わったファイル。
    pub changed: HashSet<PathBuf>,
}

enum Message {
    Target(Target),
    Rescan,
    Check(PathBuf),
    Event(notify::Result<Event>),
}

pub struct FolderWatch {
    tx: Sender<Message>,
    rx: Receiver<Scan>,
    target: Option<Target>,
    #[cfg_attr(not(test), allow(dead_code))]
    watching: Arc<AtomicBool>,
}

impl FolderWatch {
    /// `notify_ui` は、結果ができたときに呼ぶ（画面の描き直しを頼む）。
    pub fn new(notify_ui: impl Fn() + Send + 'static) -> Self {
        let (tx, messages) = channel();
        let (scans, rx) = channel();
        let watching = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            tx: tx.clone(),
            watching: watching.clone(),
            watcher: None,
            target: None,
            pending: Pending::default(),
        };
        std::thread::Builder::new()
            .name("folder-watch".into())
            .spawn(move || worker.run(messages, scans, notify_ui))
            .expect("failed to spawn folder-watch thread");
        Self {
            tx,
            rx,
            target: None,
            watching,
        }
    }

    /// 見るフォルダーと条件を伝える。同じフォルダーのまま並び順などが変わったら、読み直す。
    pub fn set_target(&mut self, target: Target) {
        if self.target.as_ref() == Some(&target) {
            return;
        }
        let rescan = self
            .target
            .as_ref()
            .is_some_and(|old| old.dir == target.dir && old.rules != target.rules);
        self.target = Some(target.clone());
        let _ = self.tx.send(Message::Target(target));
        if rescan {
            self.rescan();
        }
    }

    /// 今の一覧を読み直す。
    pub fn rescan(&self) {
        let _ = self.tx.send(Message::Rescan);
    }

    /// `path` がまだあるかを裏で確かめ、無くなっていれば一覧を読み直す。
    /// 見張っていても、場所によっては変化の知らせが届かないことがあるため。
    pub fn check(&self, path: PathBuf) {
        let _ = self.tx.send(Message::Check(path));
    }

    /// 変化を見張れているか（見張れない場所や、見張らない設定なら false）。
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_watching(&self) -> bool {
        self.watching.load(Ordering::Acquire)
    }

    /// 読み直した結果を1つ受け取る。条件が変わる前のものは捨てる。
    pub fn try_recv(&self) -> Option<Scan> {
        loop {
            let scan = self.rx.try_recv().ok()?;
            if self.target.as_ref() == Some(&scan.target) {
                return Some(scan);
            }
        }
    }
}

/// まだ読み直していない変化。
#[derive(Default)]
struct Pending {
    /// 最初と最後の変化の時刻。
    since: Option<(Instant, Instant)>,
    renames: Vec<(PathBuf, PathBuf)>,
    /// 前の名前だけが届いた名前の変更（と、組を見分ける番号）。
    renamed_from: Option<(PathBuf, Option<usize>)>,
    changed: HashSet<PathBuf>,
}

impl Pending {
    fn deadline(&self) -> Option<Instant> {
        self.since
            .map(|(first, last)| (last + QUIET).min(first + MAX_WAIT))
    }

    fn touch(&mut self) {
        let now = Instant::now();
        self.since = Some((self.since.map_or(now, |(first, _)| first), now));
    }

    fn add(&mut self, event: notify::Result<Event>, dir: &Path) {
        let Ok(event) = event else {
            // 変化が多すぎて取りこぼしたなど。読み直せば追いつく。
            return self.touch();
        };
        if event.need_rescan() {
            return self.touch();
        }
        if matches!(event.kind, EventKind::Access(_))
            || !event.paths.iter().any(|p| is_image_path(p) || p == dir)
        {
            return;
        }
        self.touch();
        match (event.kind, event.paths.as_slice()) {
            (EventKind::Modify(ModifyKind::Name(RenameMode::From)), [from]) => {
                self.renamed_from = Some((from.clone(), event.attrs.tracker()));
            }
            (EventKind::Modify(ModifyKind::Name(RenameMode::To)), [to]) => {
                let id = event.attrs.tracker();
                if let Some((from, _)) = self.renamed_from.take_if(|(_, i)| *i == id) {
                    self.renames.push((from, to.clone()));
                }
                self.changed.insert(to.clone());
            }
            (EventKind::Modify(ModifyKind::Name(RenameMode::Both)), [from, to]) => {
                // From と To の後に、まとめたものも届くことがある。
                let pair = (from.clone(), to.clone());
                if self.renames.last() != Some(&pair) {
                    self.renames.push(pair);
                }
                self.changed.insert(to.clone());
            }
            // 日時や権限だけの変化。
            (EventKind::Modify(ModifyKind::Metadata(_)), _) => {}
            (_, paths) => self.changed.extend(paths.iter().cloned()),
        }
    }
}

fn is_missing(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == ErrorKind::NotFound)
}

/// 一覧を読む。途中で読めなくなったら、残りを「無くなった」とみなさないよう、エラーにする。
fn read(target: &Target) -> std::io::Result<Vec<Entry>> {
    file_list::scan(&target.dir, &target.rules).map_err(|e| {
        // ネットワークの切断や、抜いたドライブでも NotFound になる。
        // 上のフォルダーが1つも見えなければ、フォルダーが消えたのではないとみなす。
        let parents = target.dir.ancestors().skip(1);
        if e.kind() == ErrorKind::NotFound && !parents.into_iter().any(Path::exists) {
            return ErrorKind::NotConnected.into();
        }
        e
    })
}

struct Worker {
    tx: Sender<Message>,
    watching: Arc<AtomicBool>,
    watcher: Option<RecommendedWatcher>,
    target: Option<Target>,
    pending: Pending,
}

impl Worker {
    fn run(mut self, messages: Receiver<Message>, scans: Sender<Scan>, notify_ui: impl Fn()) {
        loop {
            let message = match self.pending.deadline() {
                None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(at) => messages.recv_timeout(at.saturating_duration_since(Instant::now())),
            };
            let rescan = match message {
                Ok(Message::Target(target)) => {
                    self.set_target(target);
                    false
                }
                Ok(Message::Rescan) => true,
                Ok(Message::Check(path)) => {
                    let dir = self.target.as_ref().map(|t| t.dir.as_path());
                    dir.is_some_and(|d| {
                        // 書庫の中なら、書庫があるかを見る。
                        let in_folder = path.parent() == Some(d) && d.is_dir();
                        path.starts_with(d) && is_missing(if in_folder { &path } else { d })
                    })
                }
                Ok(Message::Event(event)) => {
                    if let Some(target) = &self.target {
                        self.pending.add(event, &target.dir);
                    }
                    // 変化が続いていても、待つ上限を過ぎたら読み直す。
                    self.pending
                        .deadline()
                        .is_some_and(|at| at <= Instant::now())
                }
                Err(RecvTimeoutError::Timeout) => true,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if !rescan {
                continue;
            }
            let pending = std::mem::take(&mut self.pending);
            let Some(target) = self.target.clone() else {
                continue;
            };
            let scan = Scan {
                entries: read(&target),
                target,
                renames: pending.renames,
                changed: pending.changed,
            };
            if scans.send(scan).is_err() {
                return; // 画面が閉じた。
            }
            notify_ui();
        }
    }

    fn set_target(&mut self, target: Target) {
        let same_watch = self
            .target
            .as_ref()
            .is_some_and(|old| old.dir == target.dir && old.watch == target.watch);
        if !same_watch {
            self.pending = Pending::default();
            // 前のフォルダーの見張りを、先に終わらせる。
            self.watcher = None;
            // 書庫の中は変わらないので、見張らない（手前に出したときに、書き換えられていないかを見る）。
            let watch = target.watch && target.dir.is_dir();
            self.watcher = watch.then(|| self.watch(&target.dir)).flatten();
            self.watching
                .store(self.watcher.is_some(), Ordering::Release);
        }
        self.target = Some(target);
    }

    /// 見張りを始める。見張れない場所なら None（ウィンドウを手前に出したときに読み直す）。
    fn watch(&self, dir: &Path) -> Option<RecommendedWatcher> {
        let tx = self.tx.clone();
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            // 読んだだけの知らせは、自分の読み込みでも届くので、ここで捨てる。
            if !event.as_ref().is_ok_and(|e| e.kind.is_access()) {
                let _ = tx.send(Message::Event(event));
            }
        })
        .ok()?;
        watcher.watch(dir, RecursiveMode::NonRecursive).ok()?;
        Some(watcher)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(watch: &FolderWatch) -> Scan {
        for _ in 0..1000 {
            if let Some(scan) = watch.try_recv() {
                return scan;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no scan");
    }

    #[test]
    fn reports_changes_once_settled() {
        let dir = tempfile::tempdir().unwrap();
        let path = |n: &str| dir.path().join(n);
        std::fs::write(path("1.png"), b"").unwrap();
        let mut watch = FolderWatch::new(|| {});
        let mut target = Target {
            dir: dir.path().to_path_buf(),
            rules: ListRules::default(),
            watch: true,
        };
        watch.set_target(target.clone());
        for _ in 0..500 {
            if watch.is_watching() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(watch.is_watching());

        // 続けて増えても、まとめて届く（遅い環境で2回に分かれることはある）。
        for i in 2..=20 {
            std::fs::write(path(&format!("{i}.png")), b"x").unwrap();
        }
        let mut scan = wait(&watch);
        while scan.entries.as_ref().unwrap().len() < 20 {
            scan = wait(&watch);
        }

        std::fs::rename(path("2.png"), path("new.png")).unwrap();
        let mut scan = wait(&watch);
        while scan.renames.is_empty() {
            scan = wait(&watch);
        }
        assert_eq!(scan.renames[0], (path("2.png"), path("new.png")));
        assert!(scan.changed.contains(&path("new.png")));

        // 並び順を変えたら、すぐ読み直す。前の条件の結果は届かない。
        target.rules.reverse = true;
        watch.set_target(target.clone());
        let scan = wait(&watch);
        assert_eq!(scan.target, target);
        assert_eq!(scan.entries.unwrap()[0].path, path("new.png"));
    }

    /// 見張りの準備ができるまで待つ。
    fn start(dir: &Path, watch: bool) -> FolderWatch {
        let mut folder = FolderWatch::new(|| {});
        folder.set_target(Target {
            dir: dir.to_path_buf(),
            rules: ListRules::default(),
            watch,
        });
        while watch && !folder.is_watching() {
            std::thread::sleep(Duration::from_millis(10));
        }
        folder
    }

    #[test]
    fn reports_files_deleted_or_moved_away() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let path = |n: &str| dir.path().join(n);
        for n in ["1.png", "2.png", "3.png"] {
            std::fs::write(path(n), b"x").unwrap();
        }
        let watch = start(dir.path(), true);
        std::fs::remove_file(path("1.png")).unwrap();
        while wait(&watch).entries.unwrap().len() != 2 {}
        // ごみ箱に入れるのと同じく、別の場所へ移す。
        std::fs::rename(path("2.png"), other.path().join("2.png")).unwrap();
        while wait(&watch).entries.unwrap().len() != 1 {}
    }

    #[test]
    fn check_finds_missing_files_without_watching() {
        let dir = tempfile::tempdir().unwrap();
        let path = |n: &str| dir.path().join(n);
        std::fs::write(path("1.png"), b"x").unwrap();
        std::fs::write(path("2.png"), b"x").unwrap();
        let watch = start(dir.path(), false);
        watch.check(path("1.png"));
        std::thread::sleep(Duration::from_millis(100));
        assert!(watch.try_recv().is_none(), "nothing is missing");
        std::fs::remove_file(path("1.png")).unwrap();
        watch.check(path("1.png"));
        let left = wait(&watch).entries.unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].path, path("2.png"));
    }

    #[test]
    fn ignores_other_files_and_reads() {
        let mut pending = Pending::default();
        let dir = Path::new("/d");
        let event = |kind, path: &str| Ok(Event::new(kind).add_path(path.into()));
        let create = EventKind::Create(notify::event::CreateKind::File);
        pending.add(event(create, "/d/a.txt"), dir);
        let read = EventKind::Access(notify::event::AccessKind::Read);
        pending.add(event(read, "/d/a.png"), dir);
        assert!(pending.deadline().is_none());
        pending.add(event(create, "/d/a.png"), dir);
        assert!(pending.deadline().is_some());
    }
}
