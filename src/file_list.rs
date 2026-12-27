//! フォルダー内の画像ファイルの一覧と並び順。

use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::view_order::ViewOrder;
use crate::{archive, source};

/// 段階1で読める形式の拡張子（小文字）。
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "bmp", "dib", "gif", "jpg", "jpeg", "jpe", "jfif", "png", "apng", "webp", "jxl", "svg", "svgz",
];

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// 並び順（シート No.84）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SortKey {
    Name,
    Modified,
    Size,
    Extension,
    Random,
}

impl SortKey {
    pub const ALL: [(SortKey, &'static str); 5] = [
        (SortKey::Name, "menu-sort-name"),
        (SortKey::Modified, "menu-sort-modified"),
        (SortKey::Size, "menu-sort-size"),
        (SortKey::Extension, "menu-sort-extension"),
        (SortKey::Random, "menu-sort-random"),
    ];
}

/// 一覧に入れるファイルと、並べ方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRules {
    pub sort: SortKey,
    pub reverse: bool,
    /// 名前の数字の並びを数として比べる。
    pub natural: bool,
    /// 隠しファイル（Linux では . で始まる名前）/ システムファイル / 両方の属性を持つ
    /// 「保護されたオペレーティング システム ファイル」も入れる。
    pub hidden: bool,
    pub system: bool,
    pub protected: bool,
    /// ランダムに並べるときの種。同じ種なら、一覧を更新しても順番が変わらない。
    pub seed: u64,
    /// エクスプローラーでの並び順。あれば、ほかの並べ方より優先する。
    pub view_order: Option<Arc<ViewOrder>>,
    /// このアプリで名前を変えたファイル。
    pub renamed: Arc<Renamed>,
}

/// 名前を変えたファイルの、並びの中での扱い。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Renamed {
    /// 今のパスと、元のパス。
    pub from: HashMap<PathBuf, PathBuf>,
    /// 変える前の場所に置いたままにする（外すと、新しい名前の場所に並べ直す）。
    pub keep_place: bool,
}

impl Renamed {
    /// 名前の変更を足す。続けて変えたときは、最初の名前を覚えておく。
    pub fn add(&mut self, old: &Path, new: &Path) {
        let first = self.from.remove(old).unwrap_or_else(|| old.to_path_buf());
        if first != new {
            self.from.insert(new.to_path_buf(), first);
        }
    }

    fn original<'a>(&'a self, path: &'a Path) -> &'a Path {
        self.from.get(path).map_or(path, PathBuf::as_path)
    }
}

impl Default for ListRules {
    fn default() -> Self {
        Self {
            sort: SortKey::Name,
            reverse: false,
            natural: true,
            hidden: false,
            system: false,
            protected: false,
            seed: 0,
            view_order: None,
            renamed: Arc::default(),
        }
    }
}

impl ListRules {
    fn allows(&self, hidden: bool, system: bool) -> bool {
        match (hidden, system) {
            (true, true) => self.protected,
            (true, false) => self.hidden,
            (false, true) => self.system,
            (false, false) => true,
        }
    }
}

/// 一覧の1つのファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    /// 更新日時と大きさ。Linux では、その順に並べるときだけ調べる（1つずつ問い合わせが要るため）。
    modified: Option<SystemTime>,
    size: u64,
}

impl Entry {
    /// `path` を調べて作る。無くなっていれば、日時と大きさは空にする。
    fn of(path: &Path) -> Self {
        let meta = source::metadata(path).ok();
        Self {
            path: path.to_path_buf(),
            modified: meta.and_then(|m| m.modified),
            size: meta.map_or(0, |m| m.len),
        }
    }
}

/// 比べるために、先に作っておく名前の形。Windows の比較の関数には UTF-16 で渡す。
#[cfg(windows)]
type Name = Vec<u16>;
#[cfg(not(windows))]
type Name = String;

fn name_of(path: &Path) -> Name {
    let name = path.file_name().unwrap_or_default();
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        name.encode_wide().chain([0]).collect()
    }
    #[cfg(not(windows))]
    name.to_string_lossy().into_owned()
}

/// 数字を数として比べる。Windows ではエクスプローラーと同じ関数を使う。
#[cfg(windows)]
fn cmp_natural(a: &Name, b: &Name) -> Ordering {
    use windows::Win32::UI::Shell::StrCmpLogicalW;
    use windows::core::PCWSTR;
    // SAFETY: どちらも 0 で終わる UTF-16 で、呼び出しの間有効。
    unsafe { StrCmpLogicalW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr())) }.cmp(&0)
}
#[cfg(not(windows))]
fn cmp_natural(a: &Name, b: &Name) -> Ordering {
    natural_cmp(a, b)
}

/// 数字も1文字ずつ比べる（英字の大文字小文字は区別しない）。
fn cmp_plain(a: &Name, b: &Name) -> Ordering {
    #[cfg(windows)]
    let lower = |s: &Name| String::from_utf16_lossy(s).to_lowercase();
    #[cfg(not(windows))]
    let lower = |s: &Name| s.to_lowercase();
    lower(a).cmp(&lower(b))
}

/// 決まった順に並べる。日時などが同じものは、名前の順にする。
/// `archive` は、書庫の中の一覧なら、その書庫。中のフォルダーごとにまとめる（ランダムのほかは）。
fn sort(entries: &mut Vec<Entry>, rules: &ListRules, archive: Option<&Path>) {
    let extension = |path: &Path| {
        let ext = path.extension().unwrap_or_default();
        ext.to_string_lossy().to_lowercase()
    };
    let shuffled = |path: &Path| {
        let mut h = DefaultHasher::new();
        (rules.seed, name_of(path)).hash(&mut h);
        // 書庫の中では、別のフォルダーに同じ名前のファイルがよくある。
        archive.map(|_| path).hash(&mut h);
        h.finish()
    };
    let archive_folder = archive.filter(|_| rules.sort != SortKey::Random);
    let folder = |path: &Path| -> Vec<Name> {
        let inner = archive_folder.and_then(|a| path.parent()?.strip_prefix(a).ok());
        let parts = inner.into_iter().flat_map(Path::components);
        parts.map(|c| name_of(c.as_ref())).collect()
    };
    let mut keyed: Vec<_> = std::mem::take(entries)
        .into_iter()
        .map(|e| {
            let original = rules.renamed.original(&e.path);
            let shown = if rules.renamed.keep_place {
                original
            } else {
                &e.path
            };
            let name = name_of(shown);
            let ext = (rules.sort == SortKey::Extension).then(|| extension(shown));
            // ランダムとエクスプローラーの並びは、名前の順ではないので、変える前の場所のままにする。
            let random = (rules.sort == SortKey::Random).then(|| shuffled(original));
            let place = rules.view_order.as_ref().map(|o| o.position(original));
            (place, folder(&e.path), (ext, random), name, e)
        })
        .collect();
    keyed.sort_by(
        |(place_a, dir_a, (ext_a, rnd_a), name_a, a),
         (place_b, dir_b, (ext_b, rnd_b), name_b, b)| {
            let first = match rules.sort {
                SortKey::Name => Ordering::Equal,
                SortKey::Modified => a.modified.cmp(&b.modified),
                SortKey::Size => a.size.cmp(&b.size),
                SortKey::Extension => ext_a.cmp(ext_b),
                SortKey::Random => rnd_a.cmp(rnd_b),
            };
            let order = first.then_with(|| cmp_name_keys(name_a, name_b, rules));
            let order = if rules.reverse {
                order.reverse()
            } else {
                order
            };
            let folders = cmp_folders(dir_a, dir_b, rules);
            let folders = match rules.reverse && rules.sort == SortKey::Name {
                true => folders.reverse(),
                false => folders,
            };
            place_a.cmp(place_b).then(folders).then(order)
        },
    );
    entries.extend(keyed.into_iter().map(|(.., e)| e));
}

/// 書庫の中のフォルダーの順。上のフォルダーのファイルを、下のフォルダーより先にする。
fn cmp_folders(a: &[Name], b: &[Name], rules: &ListRules) -> Ordering {
    let mut parts = a.iter().zip(b).map(|(a, b)| cmp_name_keys(a, b, rules));
    let first = parts.find(|o| o.is_ne());
    first.unwrap_or_else(|| a.len().cmp(&b.len()))
}

/// 名前の自然順の比較（数字の並びは数として比べ、英字の大文字小文字は区別しない）。
/// エクスプローラーと同じく、記号、数字、文字の順にする。Windows では StrCmpLogicalW を使う。
#[cfg_attr(windows, allow(dead_code))]
fn natural_cmp(a: &str, b: &str) -> Ordering {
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
                let ord = char_class(ca).cmp(&char_class(cb)).then_with(|| la.cmp(lb));
                if ord != Ordering::Equal {
                    return ord;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

/// 記号（ASCII）、数字、文字の順。
#[cfg_attr(windows, allow(dead_code))]
fn char_class(c: char) -> u8 {
    match c {
        '0'..='9' => 1,
        _ if c.is_ascii() && !c.is_ascii_alphabetic() => 0,
        _ => 2,
    }
}

#[cfg_attr(windows, allow(dead_code))]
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

/// フォルダー（または書庫）の中の画像ファイルを、決まった順に並べて返す。
pub fn scan(dir: &Path, rules: &ListRules) -> std::io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    if dir.is_file() {
        let archive = archive::open(dir)?;
        let members = archive.members().iter();
        let listed = members.filter(|m| is_member_listed(m, rules));
        entries.extend(listed.map(|m| Entry {
            path: archive.path_of(m),
            modified: m.modified,
            size: m.len,
        }));
        sort(&mut entries, rules, Some(dir));
        return Ok(entries);
    }
    for e in std::fs::read_dir(dir)? {
        entries.extend(entry_of(&e?, rules));
    }
    sort(&mut entries, rules, None);
    Ok(entries)
}

/// 書庫の中のファイルを、一覧に入れるか。書庫には属性が無いので、Linux で . から始まるものだけを隠す。
pub fn is_member_listed(member: &archive::Member, rules: &ListRules) -> bool {
    let path = Path::new(&member.name);
    let is_dot = |c: std::path::Component| c.as_os_str().as_encoded_bytes().starts_with(b".");
    let hidden = !cfg!(windows) && path.components().any(is_dot);
    is_image_path(path) && rules.allows(hidden, false)
}

/// 隠しファイルなどの設定で、除かれないものか（フォルダーにも使う）。
pub fn is_allowed(e: &std::fs::DirEntry, rules: &ListRules) -> bool {
    #[cfg(windows)]
    let (hidden, system) = {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 0x2;
        const SYSTEM: u32 = 0x4;
        // 一覧を読むときに属性も一緒に届いているので速い。
        let attributes = e.metadata().map_or(0, |m| m.file_attributes());
        (attributes & HIDDEN != 0, attributes & SYSTEM != 0)
    };
    #[cfg(not(windows))]
    let (hidden, system) = (e.file_name().as_encoded_bytes().starts_with(b"."), false);
    rules.allows(hidden, system)
}

/// 一覧に入れるファイルか。
pub fn is_listed(e: &std::fs::DirEntry, rules: &ListRules) -> bool {
    entry_of(e, rules).is_some()
}

/// 名前（パスの最後の部分）を、名前順の決まりで比べる。
pub fn cmp_names(a: &Path, b: &Path, rules: &ListRules) -> Ordering {
    cmp_name_keys(&name_of(a), &name_of(b), rules)
}

/// 名前順に並べる（フォルダーの並び。逆順などの設定は使わない）。
pub fn sort_by_name(paths: &mut Vec<PathBuf>, rules: &ListRules) {
    let mut keyed: Vec<_> = paths.drain(..).map(|p| (name_of(&p), p)).collect();
    keyed.sort_by(|(a, _), (b, _)| cmp_name_keys(a, b, rules));
    paths.extend(keyed.into_iter().map(|(_, p)| p));
}

fn cmp_name_keys(a: &Name, b: &Name, rules: &ListRules) -> Ordering {
    let order = if rules.natural {
        cmp_natural(a, b)
    } else {
        cmp_plain(a, b)
    };
    order.then_with(|| a.cmp(b))
}

/// 一覧に入れるものなら返す。
fn entry_of(e: &std::fs::DirEntry, rules: &ListRules) -> Option<Entry> {
    let path = e.path();
    if !is_image_path(&path) {
        return None;
    }
    let kind = e.file_type().ok()?;
    // シンボリックリンクは、指す先がファイルなら入れる。
    if !(kind.is_file() || kind.is_symlink() && path.is_file()) || !is_allowed(e, rules) {
        return None;
    }
    // Windows では、一覧を読むときに日時なども一緒に届いているので速い。
    let needs_meta = cfg!(windows) || matches!(rules.sort, SortKey::Modified | SortKey::Size);
    let meta = needs_meta.then(|| {
        if kind.is_symlink() {
            path.metadata()
        } else {
            e.metadata()
        }
    });
    let meta = meta.and_then(Result::ok);
    Some(Entry {
        path,
        modified: meta.as_ref().and_then(|m| m.modified().ok()),
        size: meta.map_or(0, |m| m.len()),
    })
}

/// 一覧を更新したときの、表示中のファイルの扱い。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Updated {
    /// そのまま表示を続ける。
    Kept,
    /// 名前が変わった（新しい名前のファイルを指している）。
    Renamed(PathBuf),
    /// 無くなったので、別のファイルに移った（1つも無ければ、位置も無くなる）。
    Moved,
}

/// 一覧から外したファイルと、その場所。
pub struct Removed {
    entry: Entry,
    at: usize,
}

impl Removed {
    pub fn path(&self) -> &Path {
        &self.entry.path
    }
}

/// 表示中のフォルダーと、その中での位置。
#[derive(Debug, Default, Clone)]
pub struct FileList {
    /// フォルダー。書庫の中を見ているときは、書庫のパス。
    pub dir: PathBuf,
    archive: bool,
    entries: Vec<Entry>,
    pub index: Option<usize>,
    /// 無くなったのに、表示中なので一覧に残しているファイル。ほかのファイルに移ったら外す。
    gone: Option<PathBuf>,
}

impl FileList {
    /// ファイルかフォルダーを受け取り、そのフォルダーの一覧を作る。
    /// フォルダーを渡した場合は先頭のファイルを選ぶ。書庫は、中身を1つのフォルダーとして開く。
    pub fn open(path: &Path, rules: &ListRules) -> std::io::Result<Self> {
        if let Some(archive) = Self::archive_of(path) {
            return Self::open_archive(archive, path, rules);
        }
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
        let mut entries = scan(&dir, rules)?;
        let index = match target {
            Some(t) => match position_of(&entries, t) {
                Some(i) => Some(i),
                // 拡張子などが一覧の対象外でも、指定されたファイルは開いてみる。
                None => insert(&mut entries, Entry::of(t), rules, None),
            },
            None if entries.is_empty() => None,
            None => Some(0),
        };
        Ok(Self {
            dir,
            archive: false,
            entries,
            index,
            gone: None,
        })
    }

    /// 開くと書庫の中を見ることになるなら、その書庫のパス。
    pub fn archive_of(path: &Path) -> Option<PathBuf> {
        match path.is_file() {
            true => archive::is_archive(path).then(|| path.to_path_buf()),
            false => archive::container(path),
        }
    }

    /// 書庫の中の `path` を選ぶ（無ければ先頭のファイル）。
    fn open_archive(dir: PathBuf, path: &Path, rules: &ListRules) -> std::io::Result<Self> {
        let mut entries = scan(&dir, rules)?;
        let index = match entries.iter().position(|e| e.path == path) {
            // 一覧の対象外でも、指定されたファイルは開いてみる。
            None if path != dir && source::is_file(path) => {
                insert(&mut entries, Entry::of(path), rules, Some(&dir))
            }
            None => (!entries.is_empty()).then_some(0),
            index => index,
        };
        Ok(Self {
            entries,
            index,
            ..Self::unreadable_archive(dir)
        })
    }

    /// 中を読めない書庫（中身は空として扱う）。
    pub fn unreadable_archive(dir: PathBuf) -> Self {
        Self {
            dir,
            archive: true,
            ..Self::default()
        }
    }

    /// 書庫の中を見ているか。
    pub fn is_archive(&self) -> bool {
        self.archive
    }

    fn archive(&self) -> Option<&Path> {
        self.archive.then_some(self.dir.as_path())
    }

    /// 画面に出すファイルの名前。書庫の中では、中のフォルダーも付ける。
    pub fn label(&self, path: &Path) -> String {
        let inner = self.archive().and_then(|a| path.strip_prefix(a).ok());
        let name = path.file_name().unwrap_or_default();
        let name = inner.map_or(name, Path::as_os_str);
        name.to_string_lossy().into_owned()
    }

    /// フォルダーに無い、1つだけの画像（クリップボードの画像）。
    pub fn single(path: &Path) -> Self {
        Self {
            entries: vec![Entry::of(path)],
            index: Some(0),
            ..Self::default()
        }
    }

    /// 読み直した一覧と比べて、日時か大きさが変わったファイル。日時を調べていないものは分からない。
    pub fn changed_in(&self, entries: &[Entry]) -> Vec<PathBuf> {
        let old: HashMap<_, _> = self.entries.iter().map(|e| (&e.path, e)).collect();
        let changed = entries.iter().filter(|e| {
            old.get(&e.path)
                .is_some_and(|o| o.modified.is_some() && e.modified.is_some() && **o != **e)
        });
        changed.map(|e| e.path.clone()).collect()
    }

    /// 読み直した一覧に置き換える。`renames` は、その間に変わった名前（古い順に、前と後）。
    /// 表示中のファイルが無くなったら、`keep_missing` ならそのまま表示を続け、違えば次のファイルに移る。
    pub fn update(
        &mut self,
        mut entries: Vec<Entry>,
        rules: &ListRules,
        renames: &[(PathBuf, PathBuf)],
        keep_missing: bool,
    ) -> Updated {
        let find = |entries: &[Entry], p: &Path| entries.iter().position(|e| e.path == p);
        let archive = self.archive().map(Path::to_path_buf);
        let archive = archive.as_deref();
        self.gone = None;
        let Some(current) = self.index.and_then(|i| self.entries.get(i)).cloned() else {
            self.index = (!entries.is_empty()).then_some(0);
            self.entries = entries;
            return if self.index.is_some() {
                Updated::Moved
            } else {
                Updated::Kept
            };
        };
        let mut renamed = current.path.clone();
        for (from, to) in renames {
            if *from == renamed {
                renamed = to.clone();
            }
        }
        let result;
        if let Some(i) = find(&entries, &current.path) {
            self.index = Some(i);
            result = Updated::Kept;
        } else if let Some(i) = find(&entries, &renamed) {
            self.index = Some(i);
            result = Updated::Renamed(renamed);
        } else if source::is_file(&current.path) {
            // 一覧の対象外の（指定して開いた）ファイル。
            self.index = insert(&mut entries, current, rules, archive);
            result = Updated::Kept;
        } else {
            let path = current.path.clone();
            // 無くなったファイルがあった場所を求める。
            let at = insert(&mut entries, current, rules, archive).unwrap_or(0);
            if keep_missing {
                self.gone = Some(path);
                self.index = Some(at);
                result = Updated::Kept;
            } else {
                entries.remove(at);
                self.index = (!entries.is_empty()).then(|| at.min(entries.len() - 1));
                result = Updated::Moved;
            }
        }
        self.entries = entries;
        result
    }

    /// このアプリで名前を変えたファイルを、一覧でも直す。場所は、次に一覧を読み直すときに決まる。
    pub fn rename(&mut self, old: &Path, new: &Path) {
        // 一覧に入っていた別のファイルと同じ名前になることは無い（上書きしないため）。
        if let Some(e) = self.entries.iter_mut().find(|e| e.path == old) {
            e.path = new.to_path_buf();
        }
    }

    /// このアプリで削除・移動したファイルを、一覧から外す。表示中のものなら次のファイルに移るが、
    /// `keep_shown` なら、ほかのファイルに移るまで表示を続ける。
    pub fn remove(&mut self, path: &Path, keep_shown: bool) -> Updated {
        let Some(at) = self.entries.iter().position(|e| e.path == path) else {
            return Updated::Kept;
        };
        if self.index == Some(at) && keep_shown {
            self.gone = Some(path.to_path_buf());
            return Updated::Kept;
        }
        self.entries.remove(at);
        let Some(i) = self.index else {
            return Updated::Kept;
        };
        if i != at {
            self.index = Some(i - usize::from(i > at));
            return Updated::Kept;
        }
        self.gone = None;
        self.index = (!self.entries.is_empty()).then(|| at.min(self.entries.len() - 1));
        Updated::Moved
    }

    /// `remove` で外す前に、`restore` で戻すための覚えを作る。
    pub fn removed(&self, path: &Path) -> Option<Removed> {
        let at = self.entries.iter().position(|e| e.path == path)?;
        let entry = self.entries[at].clone();
        Some(Removed { entry, at })
    }

    /// 外したファイルを、元の場所に戻す。`show` なら、そのファイルに移る。
    pub fn restore(&mut self, Removed { entry, at }: Removed, show: bool) -> Updated {
        // 外している間に一覧を読み直して、もう入っていることもある。
        let found = self.entries.iter().position(|e| e.path == entry.path);
        let at = found.unwrap_or_else(|| {
            let at = at.min(self.entries.len());
            self.entries.insert(at, entry);
            self.index = self.index.map(|i| i + usize::from(i >= at));
            at
        });
        if (show || self.index.is_none()) && self.go_to(at) {
            Updated::Moved
        } else {
            Updated::Kept
        }
    }

    /// 表示中のファイルが、もう無くなっているか。
    pub fn is_current_gone(&self) -> bool {
        self.gone.is_some()
    }

    pub fn path_at(&self, i: usize) -> Option<&Path> {
        self.entries.get(i).map(|e| e.path.as_path())
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.entries.iter().any(|e| e.path == path)
    }

    pub fn current(&self) -> Option<&Path> {
        self.index.and_then(|i| self.path_at(i))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 位置を `delta` だけ動かす。端で止まる。動いたら true。
    pub fn step(&mut self, delta: isize) -> bool {
        let Some(i) = self.index else { return false };
        let n = self.entries.len() as isize;
        self.go_to((i as isize).saturating_add(delta).clamp(0, n - 1) as usize)
    }

    pub fn go_first(&mut self) -> bool {
        self.go_to(0)
    }

    pub fn go_last(&mut self) -> bool {
        self.go_to(self.entries.len().saturating_sub(1))
    }

    /// 今のファイルとは別の、`random` で決まるファイルに移る。
    pub fn go_random(&mut self, random: u64) -> bool {
        let (Some(i), n) = (self.index, self.entries.len()) else {
            return false;
        };
        if n < 2 {
            return false;
        }
        // 今の位置を除いた n-1 個から選ぶ。
        let j = (random % (n as u64 - 1)) as usize;
        self.go_to(if j >= i { j + 1 } else { j })
    }

    pub fn go_to(&mut self, mut j: usize) -> bool {
        if j >= self.entries.len() || self.index == Some(j) {
            return false;
        }
        // 無くなったファイルから離れたら、一覧からも外す。
        if self.gone.take().is_some()
            && let Some(i) = self.index
        {
            self.entries.remove(i);
            j -= usize::from(j > i);
        }
        self.index = Some(j);
        true
    }
}

/// 並び順に合う場所に入れて、その位置を返す。
fn insert(
    entries: &mut Vec<Entry>,
    entry: Entry,
    rules: &ListRules,
    archive: Option<&Path>,
) -> Option<usize> {
    let path = entry.path.clone();
    entries.push(entry);
    sort(entries, rules, archive);
    entries.iter().position(|e| e.path == path)
}

/// 一覧の中で、`target` にあたるファイルの位置。
fn position_of(entries: &[Entry], target: &Path) -> Option<usize> {
    if let Some(i) = entries.iter().position(|e| e.path == target) {
        return Some(i);
    }
    // Windows の短い名前（ABCDEF~1.JPG）や大文字小文字の違いなど、書き方が違うとき。
    // 1つずつ OS に問い合わせると、ファイルが多いフォルダーで遅いので、本当の名前を1回だけ調べる。
    let real = target.canonicalize().ok()?;
    let name = real.file_name()?;
    entries
        .iter()
        .position(|e| e.path.file_name() == Some(name))
        .filter(|&i| entries[i].path.canonicalize().is_ok_and(|p| p == real))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_come_first() {
        let mut v = vec!["a", "1", "_", "あ", "~", "=2"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["=2", "_", "~", "1", "a", "あ"]);
    }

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

        let mut list = FileList::open(&dir.path().join("2.jpg"), &ListRules::default()).unwrap();
        let names: Vec<_> = list
            .entries
            .iter()
            .map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["1.png", "2.jpg", "3.png", "10.png"]);
        assert_eq!(list.index, Some(1));

        assert!(list.step(1));
        assert!(list.current().unwrap().ends_with("3.png"));
        assert!(list.go_last());
        assert!(!list.step(1), "stops at the end");
        assert!(list.go_first());
        assert!(!list.step(-1), "stops at the start");

        let from_dir = FileList::open(dir.path(), &ListRules::default()).unwrap();
        assert_eq!(from_dir.index, Some(0));
    }

    #[test]
    fn open_unlisted_extension_keeps_file() {
        let dir = tempfile::tempdir().unwrap();
        let odd = dir.path().join("pic.dat");
        std::fs::write(&odd, b"").unwrap();
        std::fs::write(dir.path().join("a.png"), b"").unwrap();
        let list = FileList::open(&odd, &ListRules::default()).unwrap();
        assert_eq!(list.current(), Some(odd.as_path()));
        assert_eq!(list.len(), 2);
    }

    fn names(entries: &[Entry]) -> Vec<String> {
        let name = |e: &Entry| e.path.file_name().unwrap().to_string_lossy().into_owned();
        entries.iter().map(name).collect()
    }

    fn folder(files: &[(&str, usize)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, size) in files {
            std::fs::write(dir.path().join(name), vec![0; *size]).unwrap();
        }
        dir
    }

    /// どの OS でも同じになる並び（Windows では StrCmpLogicalW が並べる）。
    #[test]
    fn sort_keys() {
        let dir = folder(&[("b10.png", 1), ("b2.jpg", 3), ("A1.webp", 2), ("_c.gif", 4)]);
        for (i, name) in ["b2.jpg", "_c.gif", "b10.png", "A1.webp"]
            .iter()
            .enumerate()
        {
            let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 + i as u64);
            let file = std::fs::File::options()
                .write(true)
                .open(dir.path().join(name));
            file.unwrap().set_modified(time).unwrap();
        }
        let list = |rules: ListRules| names(&scan(dir.path(), &rules).unwrap());
        let by = |sort| ListRules {
            sort,
            ..Default::default()
        };
        assert_eq!(
            list(by(SortKey::Name)),
            ["_c.gif", "A1.webp", "b2.jpg", "b10.png"]
        );
        let plain = ListRules {
            natural: false,
            ..by(SortKey::Name)
        };
        assert_eq!(list(plain), ["_c.gif", "A1.webp", "b10.png", "b2.jpg"]);
        assert_eq!(
            list(by(SortKey::Size)),
            ["b10.png", "A1.webp", "b2.jpg", "_c.gif"]
        );
        assert_eq!(
            list(by(SortKey::Modified)),
            ["b2.jpg", "_c.gif", "b10.png", "A1.webp"]
        );
        assert_eq!(
            list(by(SortKey::Extension)),
            ["_c.gif", "b2.jpg", "b10.png", "A1.webp"]
        );
        let reversed = ListRules {
            reverse: true,
            ..by(SortKey::Size)
        };
        assert_eq!(list(reversed), ["_c.gif", "b2.jpg", "A1.webp", "b10.png"]);
    }

    #[test]
    fn explorer_order_comes_first() {
        let dir = folder(&[("1.png", 0), ("2.png", 0), ("3.png", 0), ("4.png", 0)]);
        let names_in_view = ["3.png", "x.txt", "1.png"].map(String::from);
        let order = ViewOrder::new(dir.path().to_path_buf(), names_in_view);
        let rules = ListRules {
            reverse: true,
            view_order: Some(Arc::new(order)),
            ..Default::default()
        };
        // エクスプローラーに出ていないものは、設定の並び順で後ろに付ける。
        let list = names(&scan(dir.path(), &rules).unwrap());
        assert_eq!(list, ["3.png", "1.png", "4.png", "2.png"]);
    }

    #[test]
    fn random_order_is_stable_for_a_seed() {
        let files: Vec<_> = (0..30).map(|i| format!("{i}.png")).collect();
        let files: Vec<_> = files.iter().map(|n| (n.as_str(), 0)).collect();
        let dir = folder(&files);
        let list = |seed| {
            let rules = ListRules {
                sort: SortKey::Random,
                seed,
                ..Default::default()
            };
            names(&scan(dir.path(), &rules).unwrap())
        };
        assert_eq!(list(1), list(1));
        assert_ne!(list(1), list(2));
    }

    #[cfg(not(windows))]
    #[test]
    fn hidden_files() {
        let dir = folder(&[(".h.png", 0), ("a.png", 0)]);
        assert_eq!(
            names(&scan(dir.path(), &ListRules::default()).unwrap()),
            ["a.png"]
        );
        let rules = ListRules {
            hidden: true,
            ..Default::default()
        };
        assert_eq!(scan(dir.path(), &rules).unwrap().len(), 2);
        // 指定して開いた隠しファイルは、一覧を更新しても残る。
        let rules = ListRules::default();
        let mut list = FileList::open(&dir.path().join(".h.png"), &rules).unwrap();
        assert_eq!(list.len(), 2);
        let update = list.update(scan(dir.path(), &rules).unwrap(), &rules, &[], false);
        assert_eq!(update, Updated::Kept);
        assert!(list.current().unwrap().ends_with(".h.png"));
    }

    #[test]
    fn updates_keep_the_place() {
        let dir = folder(&[("1.png", 0), ("3.png", 0), ("5.png", 0)]);
        let rules = ListRules::default();
        let path = |n: &str| dir.path().join(n);
        let mut list = FileList::open(&path("3.png"), &rules).unwrap();

        // 増えても、同じファイルを指し続ける。
        std::fs::write(path("2.png"), b"").unwrap();
        let now = || scan(dir.path(), &rules).unwrap();
        assert_eq!(list.update(now(), &rules, &[], false), Updated::Kept);
        assert_eq!(list.index, Some(2));

        // 名前が変わったら、付いていく。
        std::fs::rename(path("3.png"), path("9.png")).unwrap();
        let renames = [(path("3.png"), path("9.png"))];
        let renamed = Updated::Renamed(path("9.png"));
        assert_eq!(list.update(now(), &rules, &renames, false), renamed);
        assert_eq!(list.index, Some(3));

        // 無くなったら、次のファイル（最後なら、前のファイル）に移る。
        std::fs::remove_file(path("9.png")).unwrap();
        assert_eq!(list.update(now(), &rules, &[], false), Updated::Moved);
        assert_eq!(list.current(), Some(path("5.png").as_path()));

        // 表示を続ける設定なら、離れるまで一覧に残す。
        assert!(list.step(-1));
        std::fs::remove_file(path("2.png")).unwrap();
        assert_eq!(list.update(now(), &rules, &[], true), Updated::Kept);
        assert!(list.is_current_gone());
        assert_eq!(names(&list.entries), ["1.png", "2.png", "5.png"]);
        assert!(list.step(1));
        assert_eq!(list.current(), Some(path("5.png").as_path()));
        assert_eq!((list.len(), list.is_current_gone()), (2, false));

        // すべて無くなり、また増えたとき。
        std::fs::remove_file(path("1.png")).unwrap();
        std::fs::remove_file(path("5.png")).unwrap();
        assert_eq!(list.update(now(), &rules, &[], false), Updated::Moved);
        assert_eq!(list.current(), None);
        std::fs::write(path("7.png"), b"").unwrap();
        assert_eq!(list.update(now(), &rules, &[], false), Updated::Moved);
        assert_eq!(list.current(), Some(path("7.png").as_path()));
    }

    #[test]
    fn renamed_files_can_keep_their_place() {
        let dir = folder(&[("1.png", 0), ("2.png", 0), ("3.png", 0)]);
        let path = |n: &str| dir.path().join(n);
        let mut renamed = Renamed::default();
        for (old, new) in [("1.png", "8.png"), ("8.png", "9.png")] {
            std::fs::rename(path(old), path(new)).unwrap();
            renamed.add(&path(old), &path(new));
        }
        let list = |keep_place, order| {
            let rules = ListRules {
                renamed: Arc::new(Renamed {
                    keep_place,
                    ..renamed.clone()
                }),
                view_order: order,
                ..Default::default()
            };
            names(&scan(dir.path(), &rules).unwrap())
        };
        assert_eq!(list(true, None), ["9.png", "2.png", "3.png"]);
        assert_eq!(list(false, None), ["2.png", "3.png", "9.png"]);
        let order = ["3.png", "1.png", "2.png"].map(String::from);
        let order = Arc::new(ViewOrder::new(dir.path().to_path_buf(), order));
        assert_eq!(list(false, Some(order)), ["3.png", "9.png", "2.png"]);
        // 元の名前に戻したら、覚えは要らない。
        renamed.add(&path("9.png"), &path("1.png"));
        assert!(renamed.from.is_empty());
    }

    #[test]
    fn removes_and_renames_by_hand() {
        let dir = folder(&[("1.png", 0), ("2.png", 0), ("3.png", 0), ("4.png", 0)]);
        let path = |n: &str| dir.path().join(n);
        let mut list = FileList::open(&path("3.png"), &ListRules::default()).unwrap();
        // 前にあるものが無くなっても、同じファイルを指し続ける。
        assert_eq!(list.remove(&path("1.png"), false), Updated::Kept);
        assert_eq!(list.current(), Some(path("3.png").as_path()));
        assert_eq!(list.remove(&path("3.png"), false), Updated::Moved);
        assert_eq!(list.current(), Some(path("4.png").as_path()));
        // 最後のものなら、前のファイルに移る。
        assert_eq!(list.remove(&path("4.png"), false), Updated::Moved);
        assert_eq!(list.current(), Some(path("2.png").as_path()));
        list.rename(&path("2.png"), &path("5.png"));
        assert_eq!(list.current(), Some(path("5.png").as_path()));
        assert_eq!(list.remove(&path("5.png"), true), Updated::Kept);
        assert!(list.is_current_gone());
        assert_eq!(list.remove(&path("5.png"), false), Updated::Moved);
        assert_eq!((list.current(), list.len()), (None, 0));
        assert!(!list.is_current_gone());
    }

    #[test]
    fn puts_back_files_that_were_not_deleted() {
        let dir = folder(&[("1.png", 0), ("2.png", 0), ("3.png", 0)]);
        let path = |n: &str| dir.path().join(n);
        let mut list = FileList::open(&path("1.png"), &ListRules::default()).unwrap();
        let take = |list: &mut FileList, n: &str| {
            let removed = list.removed(&path(n)).unwrap();
            assert_eq!(list.remove(&path(n), false), Updated::Moved);
            removed
        };
        // 続けて2つ外すと、3つ目に移っている。
        let first = take(&mut list, "1.png");
        let second = take(&mut list, "2.png");
        assert_eq!(list.current(), Some(path("3.png").as_path()));
        // 1つ目に戻る。2つ目は、表示を変えずに一覧だけに戻す。
        assert_eq!(list.restore(first, true), Updated::Moved);
        assert_eq!(list.restore(second, false), Updated::Kept);
        assert_eq!(list.current(), Some(path("1.png").as_path()));
        assert_eq!(list.len(), 3);

        // 外している間に読み直して、もう入っているときは、二重に入れない。
        let first = take(&mut list, "1.png");
        let rules = ListRules::default();
        let entries = scan(dir.path(), &rules).unwrap();
        assert_eq!(list.update(entries, &rules, &[], false), Updated::Kept);
        assert_eq!(list.restore(first, true), Updated::Moved);
        assert_eq!(list.len(), 3);
        assert_eq!(list.current(), Some(path("1.png").as_path()));

        // 1つしかなかったとき。
        let mut list = FileList::single(&path("1.png"));
        let only = take(&mut list, "1.png");
        assert_eq!(list.current(), None);
        assert_eq!(list.restore(only, false), Updated::Moved);
        assert_eq!(list.current(), Some(path("1.png").as_path()));
    }

    #[test]
    fn random_jump_never_stays() {
        let dir = folder(&[("1.png", 0), ("2.png", 0), ("3.png", 0)]);
        let mut list = FileList::open(&dir.path().join("2.png"), &ListRules::default()).unwrap();
        for r in 0..10 {
            let before = list.index;
            assert!(list.go_random(r));
            assert_ne!(list.index, before);
        }
    }

    #[test]
    fn archives_are_one_folder() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let names = [
            "10/1.png",
            "2/1.png",
            "2/b/1.png",
            "2/9.png",
            "z.png",
            "x.txt",
        ];
        for (i, name) in names.into_iter().enumerate() {
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(name, options).unwrap();
            zip.write_all(&vec![0; 100 - i]).unwrap();
        }
        zip.finish().unwrap();
        let list = |rules: &ListRules| -> Vec<String> {
            let list = FileList::open(&path, rules).unwrap();
            let labels = list.entries.iter().map(|e| list.label(&e.path));
            labels.map(|l| l.replace('\\', "/")).collect()
        };
        let rules = ListRules::default();
        let by_name = ["z.png", "2/1.png", "2/9.png", "2/b/1.png", "10/1.png"];
        assert_eq!(list(&rules), by_name);
        let reverse = ListRules {
            reverse: true,
            ..Default::default()
        };
        assert_eq!(
            list(&reverse),
            by_name.into_iter().rev().collect::<Vec<_>>()
        );
        let by_size = ListRules {
            sort: SortKey::Size,
            ..Default::default()
        };
        let sizes = ["z.png", "2/9.png", "2/1.png", "2/b/1.png", "10/1.png"];
        assert_eq!(list(&by_size), sizes);

        let inner = path.join("2").join("9.png");
        let mut opened = FileList::open(&inner, &rules).unwrap();
        assert_eq!(opened.current(), Some(inner.as_path()));
        assert!(opened.is_archive() && opened.dir == path);
        // 無い名前なら、先頭のファイル。
        let first = FileList::open(&path.join("none.png"), &rules).unwrap();
        assert_eq!(first.index, Some(0));
        // 画像でないものも、指定すれば開いてみる。
        let odd = FileList::open(&path.join("x.txt"), &rules).unwrap();
        assert_eq!((odd.len(), odd.index), (6, Some(0)));
        let entries = scan(&path, &rules).unwrap();
        assert_eq!(opened.update(entries, &rules, &[], false), Updated::Kept);
        assert_eq!(opened.current(), Some(inner.as_path()));
    }
}
