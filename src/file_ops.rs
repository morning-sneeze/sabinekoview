//! 表示中のファイルの、名前の変更・移動・コピー・削除（シート No.37〜No.40）。
//!
//! 名前の変更のほかは時間がかかることがあるので、専用のスレッドで1つずつ順に行う。

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::SystemTime;

use crate::settings::SameName;
use crate::source;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Move,
    Copy,
    /// ごみ箱に入れる。
    Trash,
    /// ごみ箱に入れずに消す。
    Delete,
}

/// 1つのファイルへの操作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub kind: Kind,
    pub path: PathBuf,
    /// 移動・コピーする先のフォルダー（削除では使わない）。
    pub dir: PathBuf,
    /// 行き先に同じ名前のファイルがあるとき（削除では使わない）。`Ask` なら、何もせず `Exists` を返す。
    pub same_name: SameName,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// 行き先に同じ名前のファイルがある。
    Exists(PathBuf),
    /// 行き先が、今のファイルそのもの。
    SameFile,
    /// 行き先のフォルダーが無い。
    NoFolder,
    /// 使う人がやめた。
    #[cfg_attr(not(windows), expect(dead_code))]
    Canceled,
    /// ごみ箱が使えない場所にある（ファイルは残っている）。
    #[cfg_attr(not(windows), expect(dead_code))]
    NoTrash,
    Other(String),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        Failure::Other(e.to_string())
    }
}

pub struct Done {
    pub job: Job,
    /// 移動・コピーでは、行き先のファイル。
    pub result: Result<Option<PathBuf>, Failure>,
}

/// ファイル操作をするスレッド。
pub struct FileOps {
    tx: Sender<(Job, isize)>,
    rx: Receiver<Done>,
    running: Vec<Job>,
}

impl FileOps {
    /// `notify_ui` は、1つ終わるたびに呼ぶ（画面の描き直しを頼む）。
    pub fn new(notify_ui: impl Fn() + Send + 'static) -> Self {
        let (tx, jobs) = channel::<(Job, isize)>();
        let (results, rx) = channel();
        std::thread::Builder::new()
            .name("file-ops".into())
            .spawn(move || {
                while let Ok((job, owner)) = jobs.recv() {
                    let result = run(&job, owner);
                    if results.send(Done { job, result }).is_err() {
                        return;
                    }
                    notify_ui();
                }
            })
            .expect("failed to spawn file-ops thread");
        Self {
            tx,
            rx,
            running: Vec::new(),
        }
    }

    /// 操作を頼む。同じファイルを操作している最中なら、何もしない。
    /// `owner` は、OS が画面を出すときの親のウィンドウ（Windows だけ。無ければ 0）。
    pub fn start(&mut self, job: Job, owner: isize) {
        if self.is_running(&job.path) {
            return;
        }
        self.running.push(job.clone());
        let _ = self.tx.send((job, owner));
    }

    pub fn is_running(&self, path: &Path) -> bool {
        self.running.iter().any(|j| j.path == path)
    }

    /// 終わっていない操作があるか。
    pub fn is_busy(&self) -> bool {
        !self.running.is_empty()
    }

    /// 終わった操作を1つ受け取る。
    pub fn try_recv(&mut self) -> Option<Done> {
        let done = self.rx.try_recv().ok()?;
        self.running.retain(|j| *j != done.job);
        Some(done)
    }
}

fn run(job: &Job, owner: isize) -> Result<Option<PathBuf>, Failure> {
    match job.kind {
        Kind::Move | Kind::Copy => {
            let target = find_target(job)?;
            if job.kind == Kind::Copy && !job.path.is_file() {
                extract(&job.path, &target)?;
            } else {
                transfer(job, &target, owner)?;
            }
            return Ok(Some(target));
        }
        Kind::Trash => trash(&job.path, owner)?,
        Kind::Delete => std::fs::remove_file(&job.path)?,
    }
    Ok(None)
}

/// 行き先のファイル。上書きしてはいけないときは Err。
fn find_target(job: &Job) -> Result<PathBuf, Failure> {
    let (path, dir) = (&job.path, &job.dir);
    if !dir.is_dir() {
        return Err(Failure::NoFolder);
    }
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput);
    let name = name.map_err(io::Error::from)?;
    // 書庫の中の名前は、ディスクで使える名前とは限らない。
    let target = match path.is_file() {
        true => dir.join(name),
        false => dir.join(usable_name(&name.to_string_lossy(), cfg!(windows))),
    };
    let rename = job.same_name == SameName::Rename;
    // 同じフォルダーへのコピーは、名前を変えるなら、複製になる。
    if is_same_file(path, &target) && !(rename && job.kind == Kind::Copy) {
        return Err(Failure::SameFile);
    }
    match target.symlink_metadata() {
        Ok(_) if rename => Ok(numbered(&target)),
        Ok(m) if m.is_dir() => Err(io::Error::from(io::ErrorKind::IsADirectory).into()),
        Ok(_) if job.same_name == SameName::Ask => Err(Failure::Exists(target)),
        _ => Ok(target),
    }
}

/// 同じフォルダーで空いている、番号を付けた名前。`a.png` なら `a (2).png` から順に探す。
pub fn numbered(path: &Path) -> PathBuf {
    let name = |n: u32| {
        let mut name = path.file_stem().unwrap_or_default().to_owned();
        name.push(format!(" ({n})"));
        if let Some(extension) = path.extension() {
            name.push(".");
            name.push(extension);
        }
        path.with_file_name(name)
    };
    let mut n = 2;
    while name(n).symlink_metadata().is_ok() {
        n += 1;
    }
    name(n)
}

/// 書き方が違っても（リンクや、大文字小文字の違いなど）同じファイルか。
/// 同じファイルに上書きすると中身が消えるので、操作の前に必ず確かめる。
fn is_same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(a), Ok(b)) = (a.metadata(), b.metadata())
            && (a.dev(), a.ino()) == (b.dev(), b.ino())
        {
            return true;
        }
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(windows)]
fn shell(job: &Path, op: crate::shell_ops::Operation, owner: isize) -> Result<(), Failure> {
    use crate::shell_ops::Outcome;
    match crate::shell_ops::run(job, op, owner) {
        Ok(Outcome::Done) => Ok(()),
        Ok(Outcome::Canceled) => Err(Failure::Canceled),
        Ok(Outcome::NoTrash) => Err(Failure::NoTrash),
        Err(e) => Err(Failure::Other(e)),
    }
}

#[cfg(windows)]
fn transfer(job: &Job, target: &Path, owner: isize) -> Result<(), Failure> {
    use crate::shell_ops::Operation;
    let op = match job.kind {
        Kind::Copy => Operation::Copy(target),
        _ => Operation::Move(target),
    };
    shell(&job.path, op, owner)
}

#[cfg(windows)]
fn trash(path: &Path, owner: isize) -> Result<(), Failure> {
    shell(path, crate::shell_ops::Operation::Trash, owner)
}

#[cfg(not(windows))]
fn trash(path: &Path, _owner: isize) -> Result<(), Failure> {
    Ok(crate::trash::put(path)?)
}

#[cfg(not(windows))]
fn transfer(job: &Job, target: &Path, _owner: isize) -> Result<(), Failure> {
    if job.kind == Kind::Copy {
        return Ok(copy_file(&job.path, target)?);
    }
    match std::fs::rename(&job.path, target) {
        // 別のドライブへは、コピーしてから元を消す。
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            copy_file(&job.path, target)?;
            Ok(std::fs::remove_file(&job.path)?)
        }
        result => Ok(result?),
    }
}

/// 更新日時も引き継いでコピーする。途中で失敗しても上書きされるファイルが壊れないよう、
/// 別の名前で書き終えてから置き換える。
#[cfg(not(windows))]
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    let time = from.metadata().and_then(|m| m.modified()).ok();
    write_whole(to, time, |part| std::fs::copy(from, part).map(|_| ()))
}

/// 書庫の中のファイルを取り出す。
fn extract(from: &Path, to: &Path) -> io::Result<()> {
    let time = source::metadata(from)?.modified;
    let data = source::read(from)?;
    write_whole(to, time, |part| std::fs::write(part, &data))
}

/// `write` で別の名前に書き終えてから、`to` に置き換える。
fn write_whole(
    to: &Path,
    time: Option<SystemTime>,
    write: impl Fn(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let name = format!(".{}-{}.part", crate::app_info::APP_ID, std::process::id());
    let part = to.with_file_name(name);
    let copy = || {
        write(&part)?;
        if let Some(time) = time {
            // 日時を変えられない場所でも、コピーは成功とする。
            let file = std::fs::OpenOptions::new().append(true).open(&part);
            let _ = file.and_then(|f| f.set_modified(time));
        }
        std::fs::rename(&part, to)
    };
    let result = copy();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// 名前に使えない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadName {
    Empty,
    /// 使えない文字がある。
    Character,
    /// OS が別の意味で使う名前や、終わり方。
    Reserved,
}

/// ファイルの名前に使えるか。
pub fn check_name(name: &str, windows: bool) -> Result<(), BadName> {
    if name.trim().is_empty() {
        return Err(BadName::Empty);
    }
    let bad = |c: char| c == '/' || c == '\0' || windows && (r#"\:*?"<>|"#.contains(c) || c < ' ');
    if name.contains(bad) {
        return Err(BadName::Character);
    }
    if name == "." || name == ".." {
        return Err(BadName::Reserved);
    }
    if windows {
        let stem = name.split('.').next().unwrap_or_default().trim_end();
        let stem = stem.to_ascii_uppercase();
        let numbered = |s: &str| {
            let n = stem.strip_prefix(s);
            n.is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit() && n != "0")
        };
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL");
        if name.ends_with(['.', ' ']) || device || numbered("COM") || numbered("LPT") {
            return Err(BadName::Reserved);
        }
    }
    Ok(())
}

/// ディスクで使える形に直した名前。
fn usable_name(name: &str, windows: bool) -> String {
    if check_name(name, windows).is_ok() {
        return name.to_owned();
    }
    let bad = |c: char| check_name(&format!("a{c}a"), windows).is_err();
    let name = name.replace(bad, "_");
    let name = name.trim_end_matches(['.', ' ']);
    match check_name(name, windows) {
        Ok(()) => name.to_owned(),
        Err(_) => format!("_{name}"),
    }
}

/// 同じフォルダーの中で名前を変え、新しいパスを返す。ほかのファイルがあれば、上書きせずに Exists。
pub fn rename(path: &Path, name: &str) -> Result<PathBuf, Failure> {
    let target = path.with_file_name(name);
    // 大文字小文字だけを変えるとき（Windows）は、変える前の自分が見つかる。
    if target.symlink_metadata().is_ok() && !is_same_name(path, &target) {
        return Err(Failure::Exists(target));
    }
    std::fs::rename(path, &target)?;
    Ok(target)
}

/// 大文字小文字の違いだけで、OS にとって同じものか。
fn is_same_name(a: &Path, b: &Path) -> bool {
    let lower = |p: &Path| {
        p.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
    };
    lower(a) == lower(b)
        && match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
}

/// 入力された行き先。相対パスは `base`（表示中のファイルのフォルダー）から。空なら None。
pub fn resolve_dir(text: &str, base: &Path) -> Option<PathBuf> {
    // エクスプローラーの「パスのコピー」は、" で囲んだものになる。
    let text = text.trim().trim_matches('"');
    if text.is_empty() {
        return None;
    }
    let dir = base.join(text);
    Some(std::path::absolute(&dir).unwrap_or(dir))
}

#[cfg(test)]
mod tests {
    use super::SameName::{Ask, Overwrite, Rename};
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    /// 一時フォルダーに、元のファイル a.png と、行き先の to を作る。
    fn place() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (path, to) = (dir.path().join("a.png"), dir.path().join("to"));
        fs::write(&path, "new").unwrap();
        fs::create_dir(&to).unwrap();
        (dir, path, to)
    }

    fn job(kind: Kind, path: &Path, dir: &Path, same_name: SameName) -> Job {
        Job {
            kind,
            path: path.to_path_buf(),
            dir: dir.to_path_buf(),
            same_name,
        }
    }

    /// ごみ箱に入れられるファイルは入れ、入れられない場所（ネットワーク）のファイルは消さずに知らせる。
    #[cfg(windows)]
    #[test]
    fn never_deletes_where_there_is_no_trash() {
        let (_dir, path, to) = place();
        let shared = to.join("b.png");
        fs::write(&shared, "new").unwrap();
        // 自分のPCの管理用の共有を通して、ネットワークの場所として開く。
        let text = shared.to_str().unwrap();
        let shared = PathBuf::from(format!(r"\\localhost\{}$\{}", &text[..1], &text[3..]));
        // OS の画面が出て止まったら、待ち続けずに失敗させる。
        let run_in_time = |path: PathBuf| {
            let (tx, rx) = channel();
            std::thread::spawn(move || tx.send(trash(&path, 0)));
            rx.recv_timeout(Duration::from_secs(60)).unwrap()
        };
        run_in_time(path.clone()).unwrap();
        assert!(!path.exists());
        if shared.exists() {
            assert_eq!(run_in_time(shared.clone()), Err(Failure::NoTrash));
            assert!(shared.exists());
        } else {
            // 管理者でなければ、共有は開けない。GitHub Actions では必ず確かめる。
            assert!(std::env::var_os("GITHUB_ACTIONS").is_none());
        }
    }

    #[test]
    fn copies_and_moves() {
        let (_dir, path, to) = place();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        file.set_modified(time).unwrap();
        drop(file);
        run(&job(Kind::Copy, &path, &to, Ask), 0).unwrap();
        assert!(path.exists());
        let target = to.join("a.png");
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        assert_eq!(target.metadata().unwrap().modified().unwrap(), time);

        // 同じ名前のファイルは、頼まれたときだけ上書きする。
        fs::write(&target, "old").unwrap();
        for kind in [Kind::Copy, Kind::Move] {
            assert_eq!(
                run(&job(kind, &path, &to, Ask), 0),
                Err(Failure::Exists(target.clone()))
            );
            assert_eq!(fs::read_to_string(&target).unwrap(), "old");
        }
        run(&job(Kind::Move, &path, &to, Overwrite), 0).unwrap();
        assert!(!path.exists());
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        assert_eq!(fs::read_dir(&to).unwrap().count(), 1);
    }

    #[test]
    fn renames_when_the_name_is_taken() {
        let (dir, path, to) = place();
        let run = |kind, dir: &Path| run(&job(kind, &path, dir, Rename), 0);
        // 空いていれば、名前は変えない。
        assert_eq!(run(Kind::Copy, &to), Ok(Some(to.join("a.png"))));
        fs::write(to.join("a.png"), "old").unwrap();
        assert_eq!(run(Kind::Copy, &to), Ok(Some(to.join("a (2).png"))));
        // 同じフォルダーでは、コピーは複製になり、移動はできない。
        let copy = dir.path().join("a (2).png");
        assert_eq!(run(Kind::Copy, dir.path()), Ok(Some(copy)));
        assert_eq!(run(Kind::Move, dir.path()), Err(Failure::SameFile));
        assert_eq!(run(Kind::Move, &to), Ok(Some(to.join("a (3).png"))));
        assert!(!path.exists());
        let read = |name: &str| fs::read_to_string(to.join(name)).unwrap();
        assert_eq!(read("a.png"), "old");
        assert_eq!(
            (read("a (2).png"), read("a (3).png")),
            ("new".into(), "new".into())
        );
        assert_eq!(fs::read_dir(&to).unwrap().count(), 3);
        fs::write(to.join("x"), "").unwrap();
        assert_eq!(numbered(&to.join("x")), to.join("x (2)"));
    }

    #[test]
    fn never_writes_over_itself() {
        let (dir, path, to) = place();
        for kind in [Kind::Copy, Kind::Move] {
            for place in [dir.path().to_path_buf(), to.join("..")] {
                let result = run(&job(kind, &path, &place, Overwrite), 0);
                assert_eq!(result, Err(Failure::SameFile));
            }
        }
        #[cfg(unix)]
        for kind in [Kind::Copy, Kind::Move] {
            let link = to.join("a.png");
            fs::hard_link(&path, &link).unwrap();
            let result = run(&job(kind, &path, &to, Overwrite), 0);
            assert_eq!(result, Err(Failure::SameFile));
            fs::remove_file(link).unwrap();
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
    }

    #[test]
    fn stops_when_the_place_is_wrong() {
        let (_dir, path, to) = place();
        let gone = run(&job(Kind::Move, &path, &to.join("none"), Overwrite), 0);
        assert_eq!(gone, Err(Failure::NoFolder));
        fs::create_dir(to.join("a.png")).unwrap();
        let folder = run(&job(Kind::Move, &path, &to, Overwrite), 0);
        assert!(matches!(folder, Err(Failure::Other(_))));
        assert!(path.exists());
    }

    #[test]
    fn deletes() {
        let (_dir, path, to) = place();
        run(&job(Kind::Delete, &path, &to, Ask), 0).unwrap();
        assert!(!path.exists());
        assert!(run(&job(Kind::Delete, &path, &to, Ask), 0).is_err());
    }

    /// Windows の本物のごみ箱に入れる（Linux の分は trash.rs で、一時フォルダーの中で確かめる）。
    #[cfg(windows)]
    #[test]
    fn puts_in_the_recycle_bin() {
        let (_dir, path, to) = place();
        run(&job(Kind::Trash, &path, &to, Ask), 0).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn works_in_order_and_ignores_repeats() {
        let (_dir, path, to) = place();
        let mut ops = FileOps::new(|| {});
        let copy = job(Kind::Copy, &path, &to, Ask);
        ops.start(copy.clone(), 0);
        ops.start(job(Kind::Delete, &path, &to, Ask), 0);
        let done = loop {
            assert!(ops.is_busy());
            if let Some(done) = ops.try_recv() {
                break done;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!((done.job, done.result), (copy, Ok(Some(to.join("a.png")))));
        assert!(!ops.is_busy());
        assert!(path.exists());
    }

    #[test]
    fn renames_without_overwriting() {
        let (dir, path, _to) = place();
        fs::write(dir.path().join("b.png"), "b").unwrap();
        assert!(matches!(rename(&path, "b.png"), Err(Failure::Exists(_))));
        let upper = rename(&path, "A.PNG").unwrap();
        assert_eq!(upper, dir.path().join("A.PNG"));
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(names.contains(&"A.PNG".into()), "{names:?}");
        assert_eq!(fs::read_to_string(dir.path().join("b.png")).unwrap(), "b");
    }

    #[test]
    fn checks_names() {
        for windows in [true, false] {
            assert_eq!(check_name("写真 1.jpg", windows), Ok(()));
            assert_eq!(check_name("console.png", windows), Ok(()));
            assert_eq!(check_name(" ", windows), Err(BadName::Empty));
            assert_eq!(check_name("a/b.png", windows), Err(BadName::Character));
            assert_eq!(check_name("..", windows), Err(BadName::Reserved));
        }
        for name in ["a:b.png", "a?.png", r"a\b", "a\tb"] {
            assert_eq!(check_name(name, true), Err(BadName::Character));
            assert_eq!(check_name(name, false), Ok(()));
        }
        for name in ["con.png", "COM1", "a.", "a "] {
            assert_eq!(check_name(name, true), Err(BadName::Reserved));
        }
    }

    #[test]
    fn relative_places_start_from_the_file() {
        let base = std::env::temp_dir();
        assert_eq!(resolve_dir("  ", &base), None);
        assert_eq!(resolve_dir("keep", &base), Some(base.join("keep")));
        let quoted = format!("\"{}\"", base.join("x").display());
        assert_eq!(resolve_dir(&quoted, Path::new("/")), Some(base.join("x")));
    }

    #[test]
    fn files_are_copied_out_of_archives() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        zip.start_file("1/a.png", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"picture").unwrap();
        zip.finish().unwrap();
        let mut job = Job {
            kind: Kind::Copy,
            path: archive.join("1").join("a.png"),
            dir: dir.path().to_path_buf(),
            same_name: Ask,
        };
        assert!(run(&job, 0).is_ok());
        let target = dir.path().join("a.png");
        assert_eq!(std::fs::read(&target).unwrap(), b"picture");
        assert_eq!(run(&job, 0), Err(Failure::Exists(target)));
        job.same_name = Overwrite;
        assert!(run(&job, 0).is_ok());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn names_from_archives_are_made_usable() {
        assert_eq!(usable_name("a.png", true), "a.png");
        assert_eq!(usable_name("a:b?.png", true), "a_b_.png");
        assert_eq!(usable_name("a:b?.png", false), "a:b?.png");
        assert_eq!(usable_name("con.png", true), "_con.png");
        assert_eq!(usable_name("a.png. ", true), "a.png");
    }
}
