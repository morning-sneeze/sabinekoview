//! 書庫（zip・7z・tar）の中のファイルを読む（シート No.185〜No.192）。
//!
//! 書庫の中のファイルは、書庫のパスの後ろに中のパスを続けて表す（`/本/a.zip/1/01.png`）。
//! 書庫をディスクに展開することはなく、要るファイルだけをメモリに読む。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use encoding_rs::Encoding;
use zip::ZipArchive;

use crate::file_list::is_image_path;

/// 書庫とみなす拡張子（小文字）。フォルダーの中から書庫を探すときに使う。
/// 開くときは、拡張子でなく中身で見分ける。
pub const ARCHIVE_EXTENSIONS: &[&str] = &[
    "zip", "cbz", "7z", "cb7", "tar", "cbt", "tgz", "tbz2", "txz", "gz", "bz2", "xz",
];

/// 開けない理由。翻訳ファイルの名前にもなる。
pub const PASSWORD: &str = "archive-error-password";
pub const METHOD: &str = "archive-error-method";
pub const RAR: &str = "archive-error-rar";
pub const REASONS: [&str; 3] = [PASSWORD, METHOD, RAR];

/// 中の1つのファイルを読む大きさの上限。壊れた書庫や、わざと大きく膨らむ書庫で、
/// メモリを使い切らないようにする。
const MAX_FILE: u64 = 2 << 30;
/// 読む前に用意しておくメモリの上限（書いてある大きさは、正しいとは限らない）。
const MAX_RESERVE: u64 = 64 << 20;
/// まとめて縮めた書庫で、ほどいた後に残しておくファイルの合計と、先にほどいておく合計（バイト）。
const KEEP_BYTES: usize = 32 << 20;
const AHEAD_BYTES: usize = 16 << 20;
/// 開いたままにしておく書庫の数。
const MAX_OPEN: usize = 2;

/// 拡張子が書庫のものか。`.gz` などは `.tar.gz` の形だけ。
pub fn is_archive_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let ext = ext.to_ascii_lowercase();
    if ["gz", "bz2", "xz"].contains(&ext.as_str()) {
        let inner = path.file_stem().map(Path::new).and_then(Path::extension);
        return inner.is_some_and(|e| e.eq_ignore_ascii_case("tar"));
    }
    ARCHIVE_EXTENSIONS.contains(&ext.as_str())
}

/// 書庫の中のファイルらしいパスなら、書庫のパス。ディスクを調べず、拡張子だけで見分ける。
pub fn guess_container(path: &Path) -> Option<&Path> {
    path.ancestors().skip(1).find(|p| is_archive_path(p))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Zip,
    SevenZ,
    Tar(Packing),
    Rar,
}

/// tar の縮め方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Packing {
    Plain,
    Gzip,
    Bzip2,
    Xz,
}

impl Packing {
    fn unpack<'a>(self, file: impl Read + 'a) -> Box<dyn Read + 'a> {
        match self {
            Packing::Plain => Box::new(file),
            Packing::Gzip => Box::new(flate2::read::MultiGzDecoder::new(file)),
            Packing::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(file)),
            Packing::Xz => Box::new(lzma_rust2::XzReader::new(file, true)),
        }
    }
}

/// 中身で見分ける。書庫でなければ None。
fn format_of(path: &Path) -> io::Result<Option<Format>> {
    let mut file = File::open(path)?;
    let head = read_head(&mut file)?;
    let packing = match head.as_slice() {
        [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] => return Ok(Some(Format::Zip)),
        [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, ..] => return Ok(Some(Format::SevenZ)),
        [b'R', b'a', b'r', b'!', 0x1A, 7, ..] => return Ok(Some(Format::Rar)),
        [0x1F, 0x8B, ..] => Packing::Gzip,
        [b'B', b'Z', b'h', ..] => Packing::Bzip2,
        [0xFD, b'7', b'z', b'X', b'Z', 0, ..] => Packing::Xz,
        _ => Packing::Plain,
    };
    let is_tar = match packing {
        Packing::Plain => is_tar_header(&head),
        // 縮めたものは、ほどいた先頭が tar かを見る（.svgz なども gzip なので）。
        _ => {
            file.rewind()?;
            read_head(&mut packing.unpack(BufReader::new(file))).is_ok_and(|h| is_tar_header(&h))
        }
    };
    Ok(is_tar.then_some(Format::Tar(packing)))
}

fn read_head(file: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut head = Vec::with_capacity(512);
    file.take(512).read_to_end(&mut head)?;
    Ok(head)
}

/// tar の先頭のブロックか（書いてあるチェックサムが合うか）。
fn is_tar_header(head: &[u8]) -> bool {
    let Ok(block) = <&[u8; 512]>::try_from(head) else {
        return false;
    };
    let sum: u32 = block
        .iter()
        .enumerate()
        .map(|(i, b)| u32::from(if (148..156).contains(&i) { b' ' } else { *b }))
        .sum();
    let text = String::from_utf8_lossy(&block[148..156]);
    let written = text.trim_matches([' ', '\0']);
    block[0] != 0 && u32::from_str_radix(written, 8) == Ok(sum)
}

/// 書庫か（RAR も含む。開くと、対応していないと分かる）。
pub fn is_archive(path: &Path) -> bool {
    matches!(format_of(path), Ok(Some(_)))
}

/// 書庫の中の1つのファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// 書庫の中でのパス（区切りは OS のもの）。
    pub name: String,
    pub modified: Option<SystemTime>,
    pub len: u64,
    /// 書庫の部品での番号。
    id: usize,
}

type Stamp = (Option<SystemTime>, u64);

fn stamp(path: &Path) -> io::Result<Stamp> {
    let meta = std::fs::metadata(path)?;
    Ok((meta.modified().ok(), meta.len()))
}

/// 開いた書庫。
pub struct Archive {
    path: PathBuf,
    stamp: Stamp,
    members: Vec<Member>,
    /// 名前から `members` の位置を引く。
    index: HashMap<String, usize>,
    content: Content,
}

enum Content {
    Zip(ZipArchive<LazyFile>),
    /// 縮めていない tar：中のファイルの始まりの位置（`Member::id`）から、そのまま読む。
    Tar,
    Solid(Arc<Solid>),
}

impl Archive {
    /// 目次を読む。
    pub fn load(path: &Path) -> io::Result<Self> {
        let stamp = stamp(path)?;
        let load = || match format_of(path)? {
            Some(Format::Zip) => load_zip(path),
            Some(Format::SevenZ) => load_7z(path),
            Some(Format::Tar(Packing::Plain)) => load_tar(path),
            Some(Format::Tar(packing)) => load_packed_tar(path, packing),
            Some(Format::Rar) => Err(io::Error::other(RAR)),
            None => Err(io::ErrorKind::InvalidData.into()),
        };
        // 壊れた書庫で部品がパニックしても、アプリは続ける。
        let (members, content) = std::panic::catch_unwind(load)
            .unwrap_or_else(|_| Err(io::Error::other("archive reader panicked")))?;
        let index = members.iter().enumerate();
        let index = index.map(|(i, m)| (m.name.clone(), i)).collect();
        Ok(Self {
            path: path.to_path_buf(),
            stamp,
            members,
            index,
            content,
        })
    }

    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// 中のファイルを表すパス。
    pub fn path_of(&self, member: &Member) -> PathBuf {
        let mut path = OsString::from(&self.path);
        path.push(std::path::MAIN_SEPARATOR_STR);
        path.push(&member.name);
        path.into()
    }

    fn find(&self, path: &Path) -> Option<usize> {
        let inner = path.strip_prefix(&self.path).ok()?;
        self.index.get(&join_names(inner.components())?).copied()
    }

    /// 中のファイルを、先頭から `limit` バイトまで読む。
    fn read(&self, member: usize, limit: u64) -> io::Result<Vec<u8>> {
        let member = &self.members[member];
        let len = member.len.min(limit);
        match &self.content {
            Content::Zip(zip) => {
                // 目次は共有したまま、ファイルは別に開くので、同時にいくつも読める。
                let mut zip = zip.clone();
                let file = zip.by_index_data(member.id).map_err(zip_error)?;
                if file.encrypted() {
                    return Err(io::Error::other(PASSWORD));
                }
                let file = zip.by_index(member.id).map_err(zip_error)?;
                read_all(&mut file.take(limit), len)
            }
            Content::Tar => {
                let mut file = File::open(&self.path)?;
                file.seek(SeekFrom::Start(member.id as u64))?;
                // 途中で切れていれば、そこまでを返す（読めたところまで表示できるように）。
                read_all(&mut file.take(len), len)
            }
            Content::Solid(solid) => {
                let mut data = Solid::read(solid, member.id)?;
                data.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
                Ok(data)
            }
        }
    }
}

fn join_names<'a>(components: impl Iterator<Item = Component<'a>>) -> Option<String> {
    let names: Option<Vec<_>> = components.map(|c| c.as_os_str().to_str()).collect();
    names.map(|n| n.join(std::path::MAIN_SEPARATOR_STR))
}

fn read_all(file: &mut dyn Read, len: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::with_capacity(len.min(MAX_RESERVE) as usize);
    file.take(MAX_FILE + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_FILE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(data)
}

/// 書庫に書いてある名前を、中のパスにする。使えない名前なら None。
fn clean_name(name: &str) -> Option<String> {
    // 区切りは / と \ の両方がありえる。上のフォルダーへ出る書き方は、除いて読む
    // （ディスクには書かないので危なくはないが、パスとして扱えなくなるため）。
    let parts = name.split(['/', '\\']);
    let parts: Vec<_> = parts
        .filter(|p| !matches!(*p, "" | "." | ".."))
        .map(|p| p.replace('\0', "_"))
        .collect();
    // macOS が足す、画像ではない付属のファイル。
    let extra = parts.first().is_some_and(|p| p == "__MACOSX")
        || parts.last().is_none_or(|p| p.starts_with("._"));
    (!extra).then(|| parts.join(std::path::MAIN_SEPARATOR_STR))
}

/// 文字の種類の分からない名前を読む。どれも同じ種類で書かれているとみなす。
fn decode_names(names: &[Vec<u8>], locale: Option<&str>) -> Vec<String> {
    use encoding_rs::{BIG5, EUC_KR, GBK, SHIFT_JIS};
    let utf8 = |b: &Vec<u8>| String::from_utf8(b.clone()).ok();
    if let Some(names) = names.iter().map(utf8).collect() {
        return names;
    }
    let locale = locale.unwrap_or_default().to_ascii_lowercase();
    let own: &Encoding = match locale.as_str() {
        l if l.starts_with("ko") => EUC_KR,
        l if l.starts_with("zh") && ["tw", "hk", "mo", "hant"].iter().any(|r| l.contains(r)) => {
            BIG5
        }
        l if l.starts_with("zh") => GBK,
        _ => SHIFT_JIS,
    };
    let decode = |encoding: &'static Encoding| -> Option<Vec<String>> {
        let decode = |b: &Vec<u8>| match std::str::from_utf8(b) {
            Ok(text) => Some(text.to_owned()),
            Err(_) => Some(
                encoding
                    .decode_without_bom_handling_and_without_replacement(b)?
                    .into_owned(),
            ),
        };
        names.iter().map(decode).collect()
    };
    let found = [own, SHIFT_JIS, GBK, BIG5, EUC_KR]
        .into_iter()
        .find_map(decode);
    found.unwrap_or_else(|| {
        let lossy = |b: &Vec<u8>| own.decode_without_bom_handling(b).0.into_owned();
        names.iter().map(lossy).collect()
    })
}

fn locale() -> Option<String> {
    sys_locale::get_locale()
}

/// 名前を直して、一覧にする。同じ名前のものは、後のものを使う。
fn to_members(files: Vec<(String, Option<SystemTime>, u64, usize)>) -> Vec<Member> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut members: Vec<Member> = Vec::with_capacity(files.len());
    for (name, modified, len, id) in files {
        let Some(name) = clean_name(&name) else {
            continue;
        };
        let member = Member {
            name: name.clone(),
            modified,
            len,
            id,
        };
        match at.get(&name) {
            Some(&i) => members[i] = member,
            None => {
                at.insert(name, members.len());
                members.push(member);
            }
        }
    }
    members
}

type Loaded = io::Result<(Vec<Member>, Content)>;

/// 要るときに開くファイル。複製すると、別に開き直す。
/// 開いたままにすると、書庫を消したり、ドライブを外したりできなくなるため。
struct LazyFile {
    path: PathBuf,
    file: Option<BufReader<File>>,
    /// まだ開いていないときの、読む位置。
    at: u64,
}

impl LazyFile {
    fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            file: None,
            at: 0,
        }
    }

    fn open(&mut self) -> io::Result<&mut BufReader<File>> {
        if self.file.is_none() {
            let mut file = File::open(&self.path)?;
            file.seek(SeekFrom::Start(self.at))?;
            self.file = Some(BufReader::with_capacity(64 << 10, file));
        }
        Ok(self.file.as_mut().expect("opened above"))
    }
}

impl Clone for LazyFile {
    fn clone(&self) -> Self {
        Self::new(&self.path)
    }
}

impl Read for LazyFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.open()?.read(buf)
    }
}

impl Seek for LazyFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        if let (None, SeekFrom::Start(at)) = (&self.file, to) {
            self.at = at;
            return Ok(at);
        }
        self.open()?.seek(to)
    }
}

fn zip_error(e: zip::result::ZipError) -> io::Error {
    use zip::result::ZipError;
    match e {
        ZipError::Io(e) => e,
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) | ZipError::InvalidPassword => {
            io::Error::other(PASSWORD)
        }
        ZipError::UnsupportedArchive(_) | ZipError::CompressionMethodNotSupported(_) => {
            io::Error::other(METHOD)
        }
        e => io::Error::other(e.to_string()),
    }
}

fn load_zip(path: &Path) -> Loaded {
    let mut zip = ZipArchive::new(LazyFile::new(path)).map_err(zip_error)?;
    let mut raw = Vec::new();
    let mut rest = Vec::new();
    for id in 0..zip.len() {
        let file = zip.by_index_data(id).map_err(zip_error)?;
        if file.is_dir() || file.is_symlink() {
            continue;
        }
        raw.push(file.name_raw().to_vec());
        rest.push((file.last_modified().and_then(dos_time), file.size(), id));
    }
    // UTF-8 の名前が別に付いていることがある。1つずつファイルを読むので、最初のもので有無を見る。
    for (name, (.., id)) in raw.iter_mut().zip(&rest) {
        if std::str::from_utf8(name).is_err() {
            let file = zip.by_index_raw(*id).map_err(zip_error)?;
            match file.extra_data().and_then(|e| unicode_path(&e, name)) {
                Some(unicode) => *name = unicode,
                None => break,
            }
        }
    }
    let names = decode_names(&raw, locale().as_deref());
    let files = names.into_iter().zip(rest);
    let files = files.map(|(n, (modified, len, id))| (n, modified, len, id));
    // 目次を読むのに開いたファイルは、閉じておく。
    let closed = zip.clone();
    Ok((to_members(files.collect()), Content::Zip(closed)))
}

/// 付け足しの情報にある、UTF-8 の名前（Info-ZIP Unicode Path）。元の名前と組になっているものだけ使う。
fn unicode_path(mut extra: &[u8], name: &[u8]) -> Option<Vec<u8>> {
    while let [a, b, c, d, rest @ ..] = extra {
        let len = usize::from(u16::from_le_bytes([*c, *d]));
        let (data, next) = rest.split_at_checked(len)?;
        if u16::from_le_bytes([*a, *b]) == 0x7075
            && let [1, c0, c1, c2, c3, text @ ..] = data
        {
            let mut crc = flate2::Crc::new();
            crc.update(name);
            let same = crc.sum() == u32::from_le_bytes([*c0, *c1, *c2, *c3]);
            return (same && std::str::from_utf8(text).is_ok()).then(|| text.to_vec());
        }
        extra = next;
    }
    None
}

/// zip の日時は、その土地の時刻で書いてある。
fn dos_time(t: zip::DateTime) -> Option<SystemTime> {
    let time = jiff::civil::DateTime::new(
        i16::try_from(t.year()).ok()?,
        t.month() as i8,
        t.day() as i8,
        t.hour() as i8,
        t.minute() as i8,
        t.second().min(59) as i8,
        0,
    );
    let time = time
        .ok()?
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .ok()?;
    unix_time(u64::try_from(time.timestamp().as_second()).ok()?)
}

fn unix_time(seconds: u64) -> Option<SystemTime> {
    let time = SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds));
    time.filter(|_| seconds > 0)
}

fn seven_error(e: sevenz_rust2::Error) -> io::Error {
    use sevenz_rust2::Error;
    match e {
        Error::Io(e, _) | Error::FileOpen(e, _) => e,
        Error::PasswordRequired | Error::MaybeBadPassword(_) => io::Error::other(PASSWORD),
        // 暗号の機能を入れていないので、パスワード付きは「知らない縮め方」になる。
        Error::UnsupportedCompressionMethod(m) if m.contains("AES") => io::Error::other(PASSWORD),
        Error::UnsupportedCompressionMethod(_) | Error::Unsupported(_) => io::Error::other(METHOD),
        e => io::Error::other(e.to_string()),
    }
}

fn load_7z(path: &Path) -> Loaded {
    let mut file = BufReader::new(File::open(path)?);
    let password = sevenz_rust2::Password::empty();
    let archive = sevenz_rust2::Archive::read(&mut file, &password).map_err(seven_error)?;
    let files = archive.files.iter().enumerate();
    let files = files
        .filter(|(_, f)| !f.is_directory() && !f.is_anti_item())
        .map(|(id, f)| {
            let modified = f.has_last_modified_date;
            let modified = modified.then(|| f.last_modified_date().into());
            (f.name().to_owned(), modified, f.size(), id)
        });
    let members = to_members(files.collect());
    let solid = Solid::new(path, Walk::SevenZ(Box::new(archive)), &members);
    Ok((members, Content::Solid(solid)))
}

/// tar の1つの項目が、中身のあるファイルなら、名前以外のこと。
fn tar_file<R: Read>(entry: &tar::Entry<R>) -> Option<(Option<SystemTime>, u64)> {
    let kind = entry.header().entry_type();
    let modified = entry.header().mtime().ok().and_then(unix_time);
    (kind.is_file() || kind.is_contiguous()).then_some((modified, entry.size()))
}

fn load_tar(path: &Path) -> Loaded {
    let mut tar = tar::Archive::new(BufReader::new(File::open(path)?));
    let (mut raw, mut rest) = (Vec::new(), Vec::new());
    for entry in tar.entries_with_seek()? {
        // 途中で切れていても、そこまでのものは見せる。
        let Ok(entry) = entry else { break };
        if let Some((modified, len)) = tar_file(&entry) {
            raw.push(entry.path_bytes().into_owned());
            rest.push((modified, len, entry.raw_file_position() as usize));
        }
    }
    let names = decode_names(&raw, locale().as_deref())
        .into_iter()
        .zip(rest);
    let files = names.map(|(n, (modified, len, at))| (n, modified, len, at));
    Ok((to_members(files.collect()), Content::Tar))
}

/// 縮めた tar は、名前を知るにも全体をほどくしかない。そのついでに、最初のほうの画像を残しておく。
fn load_packed_tar(path: &Path, packing: Packing) -> Loaded {
    let file = BufReader::new(File::open(path)?);
    let mut tar = tar::Archive::new(packing.unpack(file));
    let (mut raw, mut rest) = (Vec::new(), Vec::new());
    let mut files = BTreeMap::new();
    let mut bytes = 0;
    for (id, entry) in tar.entries()?.enumerate() {
        let Ok(mut entry) = entry else { break };
        let Some((modified, len)) = tar_file(&entry) else {
            continue;
        };
        raw.push(entry.path_bytes().into_owned());
        rest.push((modified, len, id));
        let image = entry.path().is_ok_and(|p| is_image_path(&p));
        if image && bytes + len as usize <= AHEAD_BYTES {
            let Ok(data) = read_all(&mut entry, len) else {
                break;
            };
            bytes += data.len();
            files.insert(id, Arc::new(data));
        }
    }
    let names = decode_names(&raw, locale().as_deref())
        .into_iter()
        .zip(rest);
    let list = names.map(|(n, (modified, len, id))| (n, modified, len, id));
    let members = to_members(list.collect());
    let walk = Walk::Tar(path.to_path_buf(), packing);
    let solid = Solid::new(path, walk, &members);
    let mut state = solid.lock();
    (state.files, state.bytes) = (files, bytes);
    drop(state);
    Ok((members, Content::Solid(solid)))
}

/// まとめて縮めた書庫。途中のファイルを読むには、そのかたまりの先頭からほどくしかない。
///
/// 1枚ごとに先頭からほどくと遅いので、専用のスレッドが順にほどき、読む位置の少し先で待つ。
/// ほどいたファイルは、決まった量だけ残しておく。
struct Solid {
    path: PathBuf,
    walk: Walk,
    /// ほどくついでに残すもの（画像）。
    images: HashSet<usize>,
    state: Mutex<State>,
    changed: Condvar,
}

/// かたまりを順にほどく方法。
enum Walk {
    SevenZ(Box<sevenz_rust2::Archive>),
    Tar(PathBuf, Packing),
}

#[derive(Default)]
struct State {
    /// ほどいたファイル。
    files: BTreeMap<usize, Arc<Vec<u8>>>,
    bytes: usize,
    /// 待っている読み手の数。
    wanted: HashMap<usize, usize>,
    /// 読めないと分かったもの。
    broken: Vec<(Range<usize>, String)>,
    /// 最後に頼まれたもの。この近くを残す。
    anchor: usize,
    runs: Vec<Run>,
    next_run: u64,
    closed: bool,
}

/// ほどいているスレッド。
struct Run {
    id: u64,
    block: Range<usize>,
    /// 次にほどくもの。
    at: usize,
    idle: bool,
    stop: bool,
}

impl State {
    fn is_wanted(&self, i: usize) -> bool {
        self.wanted.contains_key(&i) && !self.files.contains_key(&i)
    }

    /// スレッド `id` が `at` から先へ、ほどき進めるか。
    fn goes_on(&self, id: u64, at: usize, block: &Range<usize>) -> bool {
        let wanted = self.wanted.keys().copied();
        let mut wanted = wanted.filter(|i| (at..block.end).contains(i) && self.is_wanted(*i));
        // もっと近くまで進んでいるスレッドがあれば、そちらに任せる。
        let nearer = |i: usize| {
            let mut others = self.runs.iter().filter(|r| r.id != id && !r.stop);
            others.any(|r| r.block == *block && r.at <= i && (r.at, r.id) > (at, id))
        };
        if wanted.any(|i| !nearer(i)) {
            return true;
        }
        let ahead = self.files.range(self.anchor + 1..);
        let ahead: usize = ahead.map(|(_, f)| f.len()).sum();
        block.contains(&self.anchor) && at > self.anchor && ahead < AHEAD_BYTES
    }

    fn insert(&mut self, i: usize, data: Vec<u8>) {
        self.bytes += data.len();
        self.files.insert(i, Arc::new(data));
        self.trim();
    }

    /// 残す量を超えたら、最後に頼まれたものから遠い順に捨てる。
    fn trim(&mut self) {
        while self.bytes > KEEP_BYTES {
            let far = |i: usize| i.abs_diff(self.anchor);
            let first = self.files.keys().find(|i| !self.wanted.contains_key(i));
            let last = self
                .files
                .keys()
                .rev()
                .find(|i| !self.wanted.contains_key(i));
            let (Some(&a), Some(&b)) = (first, last) else {
                return;
            };
            let i = if far(a) >= far(b) { a } else { b };
            if i == self.anchor {
                return;
            }
            self.bytes -= self.files.remove(&i).map_or(0, |f| f.len());
        }
    }
}

impl Solid {
    fn new(path: &Path, walk: Walk, members: &[Member]) -> Arc<Self> {
        let images = members.iter().filter(|m| is_image_path(Path::new(&m.name)));
        Arc::new(Self {
            path: path.to_path_buf(),
            walk,
            images: images.map(|m| m.id).collect(),
            state: Mutex::default(),
            changed: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        let state = self.changed.wait(state);
        state.unwrap_or_else(PoisonError::into_inner)
    }

    /// `i` の入っているかたまり（部品での番号と、その中のファイル）。中身の無いファイルなら None。
    fn block_of(&self, i: usize) -> Option<(usize, Range<usize>)> {
        match &self.walk {
            Walk::SevenZ(archive) => {
                let block = (*archive.stream_map.file_block_index.get(i)?)?;
                let of = |b: &Option<usize>| *b == Some(block);
                let index = &archive.stream_map.file_block_index;
                let first = index.iter().position(of)?;
                let last = index.iter().rposition(of)?;
                Some((block, first..last + 1))
            }
            Walk::Tar(..) => Some((0, 0..usize::MAX)),
        }
    }

    fn read(this: &Arc<Self>, i: usize) -> io::Result<Vec<u8>> {
        let Some((number, block)) = this.block_of(i) else {
            return Ok(Vec::new());
        };
        if block.len() == 1 {
            // 1つずつ縮めてあるので、そのまま読める。
            let mut found = None;
            this.walk(number, block.start, &mut |_, file| {
                found = Some(read_all(file, 0)?);
                Ok(false)
            })?;
            return found.ok_or_else(|| io::ErrorKind::NotFound.into());
        }
        let mut state = this.lock();
        state.anchor = i;
        *state.wanted.entry(i).or_default() += 1;
        this.changed.notify_all();
        let result = loop {
            if let Some(file) = state.files.get(&i) {
                break Ok(file.clone());
            }
            if let Some((_, reason)) = state.broken.iter().find(|(r, _)| r.contains(&i)) {
                break Err(io::Error::other(reason.clone()));
            }
            let coming = |r: &Run| !r.stop && r.block == block && r.at <= i;
            if !state.runs.iter().any(coming)
                && let Err(e) = this.start(&mut state, number, &block)
            {
                break Err(e);
            }
            state = this.wait(state);
        };
        if let Some(n) = state.wanted.get_mut(&i) {
            *n -= 1;
            if *n == 0 {
                state.wanted.remove(&i);
            }
        }
        state.trim();
        drop(state);
        result.map(Arc::unwrap_or_clone)
    }

    /// かたまりの先頭からほどき始める。
    fn start(
        self: &Arc<Self>,
        state: &mut State,
        number: usize,
        block: &Range<usize>,
    ) -> io::Result<()> {
        // 待っているだけのスレッドは、ほどくためのメモリを持ったままなので、増やしすぎない。
        // 1つは残す（一覧の見本と表示のように、2か所を交互に読むことがあるため）。
        let idle = state.runs.iter_mut().filter(|r| r.idle && !r.stop);
        idle.rev().skip(1).for_each(|r| r.stop = true);
        state.next_run += 1;
        let id = state.next_run;
        state.runs.push(Run {
            id,
            block: block.clone(),
            at: block.start,
            idle: false,
            stop: false,
        });
        let (this, block) = (self.clone(), block.clone());
        let thread = std::thread::Builder::new().name("archive".into());
        let started = thread.spawn(move || this.run(id, number, block));
        if started.is_err() {
            state.runs.retain(|r| r.id != id);
        }
        started.map(|_| ())
    }

    fn run(&self, id: u64, number: usize, block: Range<usize>) {
        let mut visit = |i: usize, file: &mut dyn Read| {
            if !self.wait_turn(id, i, &block) {
                return Ok(false);
            }
            let state = self.lock();
            let needed = (self.images.contains(&i) || state.wanted.contains_key(&i))
                && !state.files.contains_key(&i);
            drop(state);
            let data = match needed {
                true => Some(read_all(file, 0)?),
                // 続きを読むには、要らないファイルも最後まで進める。
                false => {
                    io::copy(file, &mut io::sink())?;
                    None
                }
            };
            let mut state = self.lock();
            if let Some(data) = data {
                state.insert(i, data);
            }
            if let Some(run) = state.runs.iter_mut().find(|r| r.id == id) {
                run.at = i + 1;
            }
            self.changed.notify_all();
            Ok(true)
        };
        let walk = std::panic::AssertUnwindSafe(|| self.walk(number, block.start, &mut visit));
        let result = std::panic::catch_unwind(walk)
            .unwrap_or_else(|_| Err(io::Error::other("archive reader panicked")));
        let mut state = self.lock();
        let at = state.runs.iter().find(|r| r.id == id).map(|r| r.at);
        let stopped = state.runs.iter().any(|r| r.id == id && r.stop);
        state.runs.retain(|r| r.id != id);
        let at = at.unwrap_or(block.start);
        match result {
            // ここから先は、何度ほどいても読めない。
            Err(e) => state.broken.push((at..block.end, e.to_string())),
            Ok(()) if !stopped => {
                // 最後まで進んだのに、見つからなかったもの（書庫が書き換えられたなど）。
                let reason = io::Error::from(io::ErrorKind::NotFound).to_string();
                state.broken.push((at..block.end, reason));
            }
            Ok(()) => {}
        }
        self.changed.notify_all();
    }

    /// `i` をほどいてよくなるまで待つ。やめるなら false。
    fn wait_turn(&self, id: u64, i: usize, block: &Range<usize>) -> bool {
        let mut state = self.lock();
        loop {
            let goes_on = state.goes_on(id, i, block);
            let closed = state.closed;
            let Some(run) = state.runs.iter_mut().find(|r| r.id == id) else {
                return false;
            };
            if run.stop || closed {
                run.stop = true;
                return false;
            }
            run.idle = !goes_on;
            run.at = i;
            if goes_on {
                return true;
            }
            state = self.wait(state);
        }
    }

    /// `number` 番のかたまり（`first` から始まる）を、先頭から順に `visit` に渡す。false が返ったらやめる。
    fn walk(
        &self,
        number: usize,
        first: usize,
        visit: &mut dyn FnMut(usize, &mut dyn Read) -> io::Result<bool>,
    ) -> io::Result<()> {
        match &self.walk {
            Walk::SevenZ(archive) => {
                let mut file = BufReader::new(File::open(&self.path)?);
                let password = sevenz_rust2::Password::empty();
                let block =
                    sevenz_rust2::BlockDecoder::new(1, number, archive, &password, &mut file);
                let mut i = first;
                let mut each = |_: &sevenz_rust2::ArchiveEntry, file: &mut dyn Read| {
                    let goes_on = visit(i, file)?;
                    i += 1;
                    Ok(goes_on)
                };
                block.for_each_entries(&mut each).map_err(seven_error)?;
            }
            Walk::Tar(path, packing) => {
                let file = BufReader::new(File::open(path)?);
                let mut tar = tar::Archive::new(packing.unpack(file));
                for (i, entry) in tar.entries()?.enumerate() {
                    if !visit(i, &mut entry?)? {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }

    /// 残しているファイルと、待っているスレッドを片付ける。次に読むときは、ほどき直す。
    fn rest(&self) {
        let mut state = self.lock();
        if !state.wanted.is_empty() {
            return;
        }
        state.runs.iter_mut().for_each(|r| r.stop = true);
        state.files.clear();
        state.bytes = 0;
        self.changed.notify_all();
    }
}

impl Drop for Archive {
    fn drop(&mut self) {
        if let Content::Solid(solid) = &self.content {
            solid.close();
        }
    }
}

/// 最近使った書庫（新しい順）。
static OPEN: Mutex<Vec<Arc<Archive>>> = Mutex::new(Vec::new());

fn lock_open() -> MutexGuard<'static, Vec<Arc<Archive>>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 開いてあって、変わっていない書庫。
fn reuse(path: &Path, stamp: &Stamp) -> Option<Arc<Archive>> {
    let mut list = lock_open();
    let i = list.iter().position(|a| a.path == path)?;
    let archive = list.remove(i);
    if archive.stamp != *stamp {
        return None;
    }
    list.insert(0, archive.clone());
    Some(archive)
}

/// 書庫を開く。開いてあって、変わっていなければ、それを返す。
pub fn open(path: &Path) -> io::Result<Arc<Archive>> {
    /// 目次を読むのは1つずつ（同じ書庫を、同時に2回読まないように）。
    static LOADING: Mutex<()> = Mutex::new(());
    let stamp = stamp(path)?;
    if let Some(archive) = reuse(path, &stamp) {
        return Ok(archive);
    }
    // 大きい書庫は時間がかかるが、その間も、開いてある書庫は読める。
    let _loading = LOADING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(archive) = reuse(path, &stamp) {
        return Ok(archive);
    }
    let archive = Arc::new(Archive::load(path)?);
    let mut list = lock_open();
    list.retain(|a| a.path != path);
    list.insert(0, archive.clone());
    let keep = MAX_OPEN.min(list.len());
    let old = list.split_off(keep);
    // 使っている書庫だけが、ほどいたものを持つ。
    let unused: Vec<_> = list.iter().skip(1).cloned().collect();
    drop(list);
    drop(old);
    for archive in unused {
        if let Content::Solid(solid) = &archive.content {
            solid.rest();
        }
    }
    Ok(archive)
}

/// すべての書庫を閉じる（表示が書庫から離れたとき。メモリを空ける）。
pub fn close_all() {
    let closed = std::mem::take(&mut *lock_open());
    drop(closed);
}

/// 開いてある書庫の中のパスなら、その書庫。ディスクは調べない。
fn opened(path: &Path) -> Option<Arc<Archive>> {
    let list = lock_open();
    let found = list
        .iter()
        .find(|a| path != a.path && path.starts_with(&a.path));
    found.cloned()
}

/// 書庫の中を指すパスなら、その書庫のパス。
pub fn container(path: &Path) -> Option<PathBuf> {
    if let Some(archive) = opened(path) {
        return Some(archive.path.clone());
    }
    // ディスクにあるもの（書庫そのものや、普通のファイル）は、書庫の中ではない。
    // 上へたどって最初に見つかったものがファイルなら、それが書庫のはず。
    let found = path.ancestors().find_map(|p| {
        let meta = std::fs::metadata(p).ok()?;
        Some((p, meta.is_file()))
    });
    let (found, is_file) = found?;
    (is_file && found != path).then(|| found.to_path_buf())
}

/// 書庫の中のファイルを探す。
fn find(path: &Path) -> io::Result<(Arc<Archive>, usize)> {
    let archive = match opened(path) {
        Some(archive) => archive,
        None => open(&container(path).ok_or(io::ErrorKind::NotFound)?)?,
    };
    let member = archive.find(path).ok_or(io::ErrorKind::NotFound)?;
    Ok((archive, member))
}

/// 書庫の中のファイルの、大きさと日時。
pub fn member(path: &Path) -> io::Result<Member> {
    let (archive, i) = find(path)?;
    Ok(archive.members[i].clone())
}

/// 書庫の中のファイルを、先頭から `limit` バイトまで読む。
pub fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let (archive, i) = find(path)?;
    archive.read(i, limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    use zip::write::SimpleFileOptions;

    /// 書庫に入れるファイル。
    fn files() -> Vec<(String, Vec<u8>)> {
        let page = |i: usize| {
            let data = (0..5000 + i).map(|n| (n * (i + 3) / 7) as u8).collect();
            (format!("第{}話/{:02}.png", i / 10 + 1, i % 10), data)
        };
        let mut files: Vec<_> = (0..25).map(page).collect();
        files.push(("第1話/メモ.txt".into(), b"memo".to_vec()));
        files.push(("empty.png".into(), Vec::new()));
        files
    }

    fn write_tar(out: impl Write) {
        let mut tar = tar::Builder::new(out);
        for (name, data) in files() {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mtime(1_700_000_000);
            header.set_mode(0o644);
            tar.append_data(&mut header, name, data.as_slice()).unwrap();
        }
        tar.finish().unwrap();
    }

    fn write_7z(path: &Path, solid: bool) {
        use sevenz_rust2::{ArchiveEntry, ArchiveWriter, SourceReader};
        let mut out = ArchiveWriter::create(path).unwrap();
        let (names, data): (Vec<_>, Vec<_>) = files().into_iter().unzip();
        let entries = names.iter().map(|n| ArchiveEntry::new_file(n));
        let readers = data.into_iter().map(Cursor::new);
        if solid {
            let readers = readers.map(SourceReader::new).collect();
            out.push_archive_entries(entries.collect(), readers)
                .unwrap();
        } else {
            for (entry, reader) in entries.zip(readers) {
                out.push_archive_entry(entry, Some(reader)).unwrap();
            }
        }
        out.finish().unwrap();
    }

    use std::io::Cursor;

    fn write_zip(path: &Path) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let time = zip::DateTime::from_date_and_time(2020, 1, 2, 3, 4, 6).unwrap();
        for (name, data) in files() {
            let options = SimpleFileOptions::default().last_modified_time(time);
            zip.start_file(name, options).unwrap();
            zip.write_all(&data).unwrap();
        }
        zip.finish().unwrap();
    }

    /// 前から、後ろから、同時に読んでも、同じ中身になる。
    fn check(path: &Path) {
        assert!(is_archive(path), "{path:?}");
        let archive = Arc::new(Archive::load(path).unwrap());
        assert_eq!(archive.members().len(), files().len(), "{path:?}");
        let read = |archive: &Archive, name: &str| {
            let i = archive.find(&path.join(name)).expect(name);
            archive.read(i, u64::MAX).unwrap()
        };
        let list = files();
        for (name, data) in list.iter().rev().chain(&list) {
            assert_eq!(read(&archive, name), *data, "{path:?} {name}");
        }
        std::thread::scope(|s| {
            for skip in 0..4 {
                let (archive, list, read) = (&archive, &list, &read);
                s.spawn(move || {
                    for (name, data) in list.iter().skip(skip).step_by(3) {
                        assert_eq!(read(archive, name), *data);
                    }
                });
            }
        });
        let i = archive.find(&path.join("第1話/03.png")).unwrap();
        assert_eq!(archive.read(i, 8).unwrap(), files()[3].1[..8]);
    }

    #[test]
    fn every_format_is_read() {
        let dir = tempfile::tempdir().unwrap();
        // 拡張子でなく、中身で見分ける。
        let path = |n: &str| dir.path().join(n);
        write_zip(&path("zip.dat"));
        write_7z(&path("solid.dat"), true);
        write_7z(&path("single.dat"), false);
        write_tar(File::create(path("tar.dat")).unwrap());
        let file = |n: &str| File::create(path(n)).unwrap();
        write_tar(flate2::write::GzEncoder::new(
            file("gz.dat"),
            flate2::Compression::fast(),
        ));
        write_tar(bzip2::write::BzEncoder::new(
            file("bz2.dat"),
            bzip2::Compression::fast(),
        ));
        for name in ["zip", "solid", "single", "tar", "gz", "bz2"] {
            check(&path(&format!("{name}.dat")));
        }
        let zip = Archive::load(&path("zip.dat")).unwrap();
        let time = zip.members()[0].modified.and_then(crate::app::local_time);
        assert_eq!(time.as_deref(), Some("2020-01-02 03:04"));
        let tar = Archive::load(&path("gz.dat")).unwrap();
        assert_eq!(tar.members()[0].modified, unix_time(1_700_000_000));
    }

    /// 残しておく量を超える書庫でも、行き来して読める。
    #[test]
    fn a_large_solid_archive_is_read_back_and_forth() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.tar.gz");
        let out = File::create(&path).unwrap();
        let out = flate2::write::GzEncoder::new(out, flate2::Compression::fast());
        let mut tar = tar::Builder::new(out);
        const SIZE: usize = 4 << 20;
        for i in 0..40u8 {
            let mut header = tar::Header::new_gnu();
            header.set_size(SIZE as u64);
            header.set_mode(0o644);
            let data = vec![i; SIZE];
            let name = format!("{i:02}.png");
            tar.append_data(&mut header, name, data.as_slice()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        let archive = Archive::load(&path).unwrap();
        for i in [0, 1, 39, 38, 2, 20, 21, 0] {
            let data = archive.read(i, u64::MAX).unwrap();
            assert!(data.len() == SIZE && data.iter().all(|b| *b == i as u8));
        }
        let Content::Solid(solid) = &archive.content else {
            panic!()
        };
        let state = solid.lock();
        assert!(state.bytes <= KEEP_BYTES);
        assert_eq!(state.bytes, state.files.values().map(|f| f.len()).sum());
        assert!(state.runs.len() <= 3);
    }

    #[test]
    fn broken_and_unsupported_archives_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        std::fs::write(&path, b"Rar!\x1a\x07\x01\0rest").unwrap();
        assert!(is_archive(&path));
        let error = Archive::load(&path).err().unwrap();
        assert_eq!(error.to_string(), RAR);
        std::fs::write(&path, b"PK\x03\x04 broken").unwrap();
        assert!(Archive::load(&path).is_err());
        // 途中で切れたもの。読めないだけで、止まったりはしない。
        write_7z(&path, true);
        let whole = std::fs::read(&path).unwrap();
        std::fs::write(&path, &whole[..whole.len() / 2]).unwrap();
        assert!(Archive::load(&path).is_err());
        let gz = File::create(&path).unwrap();
        write_tar(flate2::write::GzEncoder::new(
            gz,
            flate2::Compression::fast(),
        ));
        let whole = std::fs::read(&path).unwrap();
        std::fs::write(&path, &whole[..whole.len() / 2]).unwrap();
        let archive = Archive::load(&path).unwrap();
        assert!((1..files().len()).contains(&archive.members().len()));
        assert_eq!(archive.read(0, u64::MAX).unwrap(), files()[0].1);
        let _ = archive.read(archive.members().len() - 1, u64::MAX);
        // 縮めた SVG などは、書庫ではない。
        let mut gz = flate2::write::GzEncoder::new(
            File::create(&path).unwrap(),
            flate2::Compression::fast(),
        );
        gz.write_all(b"<svg/>").unwrap();
        gz.finish().unwrap();
        assert!(!is_archive(&path));
    }

    #[test]
    fn names_are_cleaned() {
        let clean = |n: &str| clean_name(n).map(|n| n.replace('\\', "/"));
        assert_eq!(clean("a\\b/c.png").as_deref(), Some("a/b/c.png"));
        assert_eq!(clean("/../../etc/./x.png").as_deref(), Some("etc/x.png"));
        assert_eq!(clean("__MACOSX/a/._1.png"), None);
        assert_eq!(clean("a/._1.png"), None);
        assert_eq!(clean("../"), None);
    }

    #[test]
    fn old_names_are_decoded() {
        // 「表紙」の「表」は、2バイト目が \ と同じ。
        let sjis = [0x95, 0x5C, 0x8E, 0x86, b'.', b'p', b'n', b'g'];
        let names = [b"a.png".to_vec(), sjis.to_vec()];
        assert_eq!(decode_names(&names, Some("ja-JP")), ["a.png", "表紙.png"]);
        assert_eq!(decode_names(&names, None), ["a.png", "表紙.png"]);
        let utf8 = ["表紙.png".as_bytes().to_vec()];
        assert_eq!(decode_names(&utf8, Some("ja-JP")), ["表紙.png"]);
        let (gbk, ..) = encoding_rs::GBK.encode("封面");
        assert_eq!(decode_names(&[gbk.to_vec()], Some("zh-CN")), ["封面"]);
    }

    #[test]
    fn paths_in_archives() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("本.zip");
        write_zip(&path);
        let inner = path.join("第1話").join("01.png");
        assert_eq!(container(&inner), Some(path.clone()));
        assert_eq!(container(&path), None);
        assert_eq!(container(&dir.path().join("none.png")), None);
        assert_eq!(read(&inner, u64::MAX).unwrap(), files()[1].1);
        assert_eq!(member(&inner).unwrap().len, 5001);
        assert!(read(&path.join("none.png"), 1).is_err());
        assert_eq!(guess_container(&inner), Some(path.as_path()));
        assert_eq!(guess_container(&path), None);
        for name in ["a.ZIP", "a.cbz", "a.tar.gz", "a.tgz", "a.tar.xz"] {
            assert!(is_archive_path(Path::new(name)), "{name}");
        }
        assert!(!is_archive_path(Path::new("a.gz")));
        // 書き換えられたら、読み直す。
        std::fs::remove_file(&path).unwrap();
        assert!(open(&path).is_err());
    }
}
