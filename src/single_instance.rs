//! 多重起動を許可しないとき、動いているウィンドウにファイルを渡す（シート No.121）。
//!
//! 先に起動したものが受け付け口（Windows は名前付きパイプ、Linux は Unix ドメインソケット）を開き、
//! 後から起動したものは、そこへ渡して終わる。受け付け口の名前は設定を置くフォルダーごとに変えるので、
//! 別の場所に置いた SabiNekoView とは混ざらない。

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::app_info;

/// 後から起動したものから渡されたもの。
#[derive(Debug, PartialEq, Eq)]
pub struct Handover {
    /// 開くファイル（またはフォルダー）。無ければ、手前に出すだけ。
    pub path: Option<PathBuf>,
    /// そのとき手前にあったウィンドウ（エクスプローラーの並び順を読むため）。
    pub foreground: u64,
    /// 開いたら、自動スライドを始める。
    pub slide: bool,
}

pub enum Start {
    /// 渡したので、このまま終わる。
    HandedOver,
    /// 普通に起動する。受け付け口を開けなければ None。
    Run(Option<Inbox>),
}

/// 渡されるのを受け取る側。
pub struct Inbox {
    rx: Receiver<Handover>,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    /// 終わる途中なので、もう受け取らない。
    closing: AtomicBool,
    /// 届いたときに画面を起こす。
    ctx: Mutex<Option<egui::Context>>,
}

impl Inbox {
    /// 届いたときに描き直しを頼む画面を決める。
    pub fn wake(&self, ctx: egui::Context) {
        *lock(&self.shared.ctx) = Some(ctx);
    }

    pub fn try_recv(&self) -> Option<Handover> {
        self.rx.try_recv().ok()
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::Release);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `dir` は設定を置くフォルダー。`/user=名前` で設定を分けたウィンドウどうしも、混ざらない。
fn name_of(dir: &Path) -> String {
    let mut h = DefaultHasher::new();
    if cfg!(windows) {
        // Windows のフォルダーの名前は、大文字と小文字を区別しない。
        dir.to_string_lossy().to_lowercase().hash(&mut h);
    } else {
        dir.hash(&mut h);
    }
    format!("{}-{:016x}", app_info::APP_ID, h.finish())
}

/// 動いているものがあれば渡し、無ければ受け付け口を開く。
pub fn start(dir: &Path, handover: &Handover) -> Start {
    start_at(&name_of(dir), handover)
}

/// 起動した後で、受け付け口を開く。ほかのウィンドウが開いていれば、それが終わるまで裏で待つ。
pub fn open_when_free(dir: &Path, ctx: egui::Context) -> Receiver<Inbox> {
    let name = name_of(dir);
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let inbox = loop {
            if let Some(inbox) = open_at(&name) {
                break inbox;
            }
            std::thread::sleep(RETRY_INTERVAL);
        };
        inbox.wake(ctx.clone());
        let _ = tx.send(inbox);
        ctx.request_repaint();
    });
    rx
}

/// 受け付け口を開く。ほかのウィンドウが開いていれば None。
fn open_at(name: &str) -> Option<Inbox> {
    // Linux では、開いているものがあっても奪えてしまうので、先に確かめる。
    #[cfg(unix)]
    if os::connect(name).is_some() {
        return None;
    }
    listen(name)?
}

/// 受け付け口を開いて、待ち始める。内側の None は、開けたが待てなかったとき。
fn listen(name: &str) -> Option<Option<Inbox>> {
    let server = os::listen(name)?;
    let (tx, rx) = channel();
    let shared = Arc::new(Shared::default());
    let for_thread = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("single-instance".into())
        .spawn(move || os::serve(server, |stream| receive(stream, &tx, &for_thread)));
    Some(spawned.is_ok().then_some(Inbox { rx, shared }))
}

fn start_at(name: &str, handover: &Handover) -> Start {
    // 同時に起動したときは、受け付け口を開くのに負けることがあるので、もう一度渡してみる。
    for _ in 0..2 {
        if let Some(mut stream) = os::connect(name)
            && send(&mut stream, handover).is_ok_and(|taken| taken)
        {
            return Start::HandedOver;
        }
        if let Some(inbox) = listen(name) {
            return Start::Run(inbox);
        }
    }
    Start::Run(None)
}

/// ほかのウィンドウが受け付け口を閉じたかを、確かめる間隔。
const RETRY_INTERVAL: Duration = Duration::from_millis(300);

const TAKEN: u8 = 1;
const REFUSED: u8 = 0;
/// 受け取るパスの長さの上限（バイト）。
const MAX_PATH_BYTES: u32 = 256 * 1024;

/// 渡して、受け取られたかを返す。
fn send(stream: &mut (impl Read + Write), h: &Handover) -> std::io::Result<bool> {
    let path = h.path.as_deref().map(os::to_bytes).unwrap_or_default();
    let mut message = h.foreground.to_le_bytes().to_vec();
    message.extend((path.len() as u32).to_le_bytes());
    message.extend(path);
    message.push(u8::from(h.slide));
    stream.write_all(&message)?;
    let mut answer = [REFUSED];
    stream.read_exact(&mut answer)?;
    Ok(answer[0] == TAKEN)
}

fn receive(
    stream: &mut (impl Read + Write),
    tx: &Sender<Handover>,
    shared: &Shared,
) -> std::io::Result<()> {
    let mut foreground = [0; 8];
    let mut len = [0; 4];
    stream.read_exact(&mut foreground)?;
    stream.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len);
    if len > MAX_PATH_BYTES {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut path = vec![0; len as usize];
    stream.read_exact(&mut path)?;
    let mut slide = [0];
    stream.read_exact(&mut slide)?;
    let handover = Handover {
        path: (!path.is_empty()).then(|| os::from_bytes(path)),
        foreground: u64::from_le_bytes(foreground),
        slide: slide[0] != 0,
    };
    let taken = !shared.closing.load(Ordering::Acquire) && tx.send(handover).is_ok();
    stream.write_all(&[if taken { TAKEN } else { REFUSED }])?;
    stream.flush()?;
    if let Some(ctx) = &*lock(&shared.ctx) {
        ctx.request_repaint();
    }
    Ok(())
}

#[cfg(unix)]
mod os {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    /// 本人だけが読み書きできる、実行中だけの場所。無い環境では、多重起動を止めない。
    fn socket(name: &str) -> Option<PathBuf> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty())?;
        Some(Path::new(&dir).join(format!("{name}.sock")))
    }

    fn limit(stream: &UnixStream) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    }

    pub fn connect(name: &str) -> Option<UnixStream> {
        let stream = UnixStream::connect(socket(name)?).ok()?;
        limit(&stream);
        Some(stream)
    }

    pub fn listen(name: &str) -> Option<UnixListener> {
        let path = socket(name)?;
        // つながらなかったので、残っているのは前に終わったもののファイル。
        let _ = std::fs::remove_file(&path);
        UnixListener::bind(path).ok()
    }

    pub fn serve(server: UnixListener, on: impl Fn(&mut UnixStream) -> std::io::Result<()>) {
        for mut stream in server.incoming().filter_map(Result::ok) {
            limit(&stream);
            let _ = on(&mut stream);
        }
    }

    pub fn to_bytes(path: &Path) -> Vec<u8> {
        path.as_os_str().as_bytes().to_vec()
    }

    pub fn from_bytes(bytes: Vec<u8>) -> PathBuf {
        std::ffi::OsString::from_vec(bytes).into()
    }
}

#[cfg(windows)]
mod os {
    use std::ffi::OsString;
    use std::fs::{File, OpenOptions};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use windows::Win32::Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    use windows::core::HSTRING;

    fn pipe(name: &str) -> String {
        format!(r"\\.\pipe\{name}")
    }

    pub fn connect(name: &str) -> Option<File> {
        for _ in 0..50 {
            match OpenOptions::new().read(true).write(true).open(pipe(name)) {
                Ok(file) => {
                    // 動いているほうが、自分で手前に出られるようにする
                    // （Windows は、今操作しているプログラムにだけそれを許す）。
                    // SAFETY: 引数は決まった値だけ。
                    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                    return Some(file);
                }
                // ほかの相手と話している最中。
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => return None,
            }
        }
        None
    }

    pub fn listen(name: &str) -> Option<File> {
        // SAFETY: 名前は呼び出しの間有効。できたハンドルは File が持って閉じる。
        // 既定の権限では、書き込めるのは同じユーザーと管理者だけ。
        unsafe {
            let handle = CreateNamedPipeW(
                &HSTRING::from(pipe(name)),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                4096,
                4096,
                0,
                None,
            );
            (!handle.is_invalid()).then(|| File::from_raw_handle(handle.0))
        }
    }

    pub fn serve(mut server: File, on: impl Fn(&mut File) -> std::io::Result<()>) {
        let handle = HANDLE(server.as_raw_handle());
        loop {
            // SAFETY: handle は server が生きている間有効。
            let connected = unsafe { ConnectNamedPipe(handle, None) };
            // 待つ前に相手がつないでいたときは、このエラーになる。
            if connected.is_err_and(|e| e.code() != ERROR_PIPE_CONNECTED.to_hresult()) {
                return;
            }
            let _ = on(&mut server);
            // 相手が返事を読み終えるまで待ってから切る（FlushFileBuffers）。先に切ると返事が失われ、
            // 相手が同じものをもう一度渡してくる。`flush` は、Windows の File では何もしない。
            let _ = server.sync_all();
            // SAFETY: 上と同じ。
            let _ = unsafe { DisconnectNamedPipe(handle) };
        }
    }

    pub fn to_bytes(path: &Path) -> Vec<u8> {
        path.as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    pub fn from_bytes(bytes: Vec<u8>) -> PathBuf {
        let wide: Vec<u16> = bytes
            .as_chunks()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        OsString::from_wide(&wide).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(inbox: &Inbox) -> Handover {
        for _ in 0..500 {
            if let Some(h) = inbox.try_recv() {
                return h;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("nothing arrived");
    }

    #[test]
    fn opens_after_startup_unless_taken() {
        let name = format!("sabinekoview-test-late-{}", std::process::id());
        let inbox = match open_at(&name) {
            Some(inbox) => inbox,
            // 実行中だけの場所が無い環境（一部の CI）では、確かめられない。
            None if cfg!(unix) => return,
            None => panic!("nobody else is listening"),
        };
        assert!(open_at(&name).is_none());
        let handover = Handover {
            path: Some("a.png".into()),
            foreground: 0,
            slide: false,
        };
        assert!(matches!(start_at(&name, &handover), Start::HandedOver));
        assert_eq!(wait(&inbox), handover);
    }

    #[test]
    fn hands_over_to_the_first_one() {
        let name = format!("sabinekoview-test-{}", std::process::id());
        let handover = |path: &str| Handover {
            path: Some(path.into()),
            foreground: 7,
            slide: true,
        };
        let inbox = match start_at(&name, &handover("first.png")) {
            Start::Run(Some(inbox)) => inbox,
            // 実行中だけの場所が無い環境（一部の CI）では、確かめられない。
            Start::Run(None) if cfg!(unix) => return,
            _ => panic!("the first one should run"),
        };
        for path in ["画像 1.png", "b.png"] {
            assert!(matches!(
                start_at(&name, &handover(path)),
                Start::HandedOver
            ));
            assert_eq!(wait(&inbox), handover(path));
        }
        // 続けて渡しても、返事が失われて二重に届くことがない。
        for i in 0..200 {
            let sent = handover(&format!("{i}.png"));
            assert!(matches!(start_at(&name, &sent), Start::HandedOver));
            assert_eq!(wait(&inbox), sent);
        }
        let empty = Handover {
            path: None,
            foreground: 0,
            slide: false,
        };
        assert!(matches!(start_at(&name, &empty), Start::HandedOver));
        assert_eq!(wait(&inbox), empty);
        // 終わる途中のものは受け取らないので、自分で開く。
        drop(inbox);
        assert!(matches!(start_at(&name, &empty), Start::Run(_)));
    }
}
