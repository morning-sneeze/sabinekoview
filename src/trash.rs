//! Linux のごみ箱（freedesktop.org のごみ箱の仕様 1.0）。ファイルマネージャーのごみ箱と同じもので、
//! そちらから元に戻せる。
//!
//! ホームと同じ場所のファイルは `~/.local/share/Trash`、USBメモリーなどほかの場所のファイルは、
//! その場所の `.Trash/番号` か `.Trash-番号` に入れる。ほかの場所へのコピーはしない。

use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// 1つのごみ箱。
struct Trash {
    dir: PathBuf,
    /// ホームのごみ箱では None。ほかの場所では、元の場所をここからの相対パスで書く。
    top: Option<PathBuf>,
}

/// ファイルをごみ箱に入れる。
pub fn put(path: &Path) -> io::Result<()> {
    put_with(path, home_trash().as_deref())
}

fn home_trash() -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let data =
        absolute("XDG_DATA_HOME").or_else(|| Some(absolute("HOME")?.join(".local/share")))?;
    Some(data.join("Trash"))
}

fn put_with(path: &Path, home: Option<&Path>) -> io::Result<()> {
    // 途中のフォルダーのシンボリックリンクは解決し、ファイル自身のリンクはたどらない（リンクを捨てる）。
    let path = std::path::absolute(path)?;
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let path = parent.canonicalize()?.join(name);
    let meta = path.symlink_metadata()?;

    if let Some(home) = home
        && make_dir(home).is_ok()
        && home.metadata()?.dev() == meta.dev()
    {
        let trash = Trash {
            dir: home.to_path_buf(),
            top: None,
        };
        return trash.take(&path);
    }
    let top = top_of(&path, meta.dev())?;
    // 持ち主の番号。/proc/self は、このプロセスの持ち主のものになっている。
    let uid = fs::metadata("/proc/self")?.uid();
    let shared = top.join(".Trash");
    let usable = shared
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && m.permissions().mode() & 0o1000 != 0);
    let mut last = None;
    let own = top.join(format!(".Trash-{uid}"));
    let dirs = usable.then(|| shared.join(uid.to_string()));
    for dir in dirs.into_iter().chain([own]) {
        // ほかの人が置いたリンクの先に入れない。
        let made = make_dir(&dir).and_then(|()| dir.symlink_metadata());
        match made {
            Ok(m) if m.is_dir() && m.uid() == uid => {
                let trash = Trash {
                    dir,
                    top: Some(top.clone()),
                };
                return trash.take(&path);
            }
            Ok(_) => last = Some(io::ErrorKind::PermissionDenied.into()),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| io::ErrorKind::NotFound.into()))
}

/// `path` のある場所（マウントポイント）の、いちばん上のフォルダー。
fn top_of(path: &Path, dev: u64) -> io::Result<PathBuf> {
    let mut top = None;
    for dir in path.ancestors().skip(1) {
        if dir.metadata()?.dev() != dev {
            break;
        }
        top = Some(dir);
    }
    top.map(Path::to_path_buf)
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// 自分だけが読めるフォルダーを作る（もうあれば何もしない）。
fn make_dir(dir: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)
}

impl Trash {
    fn take(&self, path: &Path) -> io::Result<()> {
        let (files, info) = (self.dir.join("files"), self.dir.join("info"));
        make_dir(&files)?;
        make_dir(&info)?;
        let original = match &self.top {
            Some(top) => path.strip_prefix(top).unwrap_or(path),
            None => path,
        };
        let text = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            encode(original.as_os_str()),
            jiff::Timestamp::now()
                .to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%dT%H:%M:%S"),
        );
        let (mut file, info_path, target) = reserve(&files, &info, path)?;
        let result = file
            .write_all(text.as_bytes())
            .and_then(|()| fs::rename(path, &target));
        if result.is_err() {
            let _ = fs::remove_file(info_path);
        }
        result
    }
}

/// ごみ箱の中でまだ使われていない名前を決める。先に info のファイルを作って、名前を押さえる。
fn reserve(files: &Path, info: &Path, path: &Path) -> io::Result<(File, PathBuf, PathBuf)> {
    let stem = path.file_stem().unwrap_or_default();
    for n in 1..10_000 {
        let mut name = stem.to_os_string();
        if n > 1 {
            name.push(format!(".{n}"));
        }
        if let Some(ext) = path.extension() {
            name.push(".");
            name.push(ext);
        }
        let target = files.join(&name);
        name.push(".trashinfo");
        let info_path = info.join(&name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_path)
        {
            // info が無いのに中身だけが残っていたら、それを上書きしない。
            Ok(_) if target.symlink_metadata().is_ok() => {
                let _ = fs::remove_file(info_path);
            }
            Ok(file) => return Ok((file, info_path, target)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// URL と同じ書き方で、英数字と一部の記号のほかを %XX にする。
pub fn encode(path: &OsStr) -> String {
    let mut out = String::new();
    for &b in path.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_files_with_their_original_place() {
        let dir = tempfile::tempdir().unwrap();
        let trash = dir.path().join("Trash");
        let path = dir.path().join("写真 1.jpg");
        for text in ["a", "b"] {
            fs::write(&path, text).unwrap();
            put_with(&path, Some(&trash)).unwrap();
            assert!(!path.exists());
        }
        let read = |p: &str| fs::read_to_string(trash.join(p)).unwrap();
        // 同じ名前のものを捨てても、前のものは残る。
        assert_eq!(read("files/写真 1.jpg"), "a");
        assert_eq!(read("files/写真 1.2.jpg"), "b");
        let info = read("info/写真 1.jpg.trashinfo");
        assert!(info.starts_with("[Trash Info]\nPath=/"), "{info}");
        assert!(info.contains("/%E5%86%99%E7%9C%9F%201.jpg\nDeletionDate=2"));
        assert_eq!(info.lines().last().unwrap().len(), 32);
        let mode = trash.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn never_overwrites_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let trash = dir.path().join("Trash");
        fs::create_dir_all(trash.join("files")).unwrap();
        fs::write(trash.join("files/a.png"), "old").unwrap();
        fs::write(dir.path().join("a.png"), "new").unwrap();
        put_with(&dir.path().join("a.png"), Some(&trash)).unwrap();
        let read = |p: &str| fs::read_to_string(trash.join(p)).unwrap();
        assert_eq!(read("files/a.png"), "old");
        assert_eq!(read("files/a.2.png"), "new");
        assert!(!trash.join("info/a.png.trashinfo").exists());
    }

    #[test]
    fn a_missing_file_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let trash = dir.path().join("Trash");
        assert!(put_with(&dir.path().join("none.png"), Some(&trash)).is_err());
        assert!(!trash.join("info").exists());
    }

    /// 別の場所（/dev/shm）のファイルは、その場所のごみ箱に入れる。
    #[test]
    fn other_places_have_their_own_trash() {
        let home = tempfile::tempdir().unwrap();
        let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
            return;
        };
        let dev = |p: &Path| p.metadata().unwrap().dev();
        if dev(home.path()) == dev(other.path()) {
            return;
        }
        let top = top_of(&other.path().join("a.png"), dev(other.path())).unwrap();
        assert_eq!(top, Path::new("/dev/shm"));
    }
}
