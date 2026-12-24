//! フォルダーや設定の画面を、OSの標準の仕組みで開く。
//! Windows は ShellExecute、Linux は xdg-open（どちらも、ふだん使うファイルマネージャーなどが開く）。

use std::ffi::OsStr;
use std::path::Path;

use crate::apps::{App, Launch, Params};

/// フォルダーをファイルマネージャーで開く。開くのを待たずに戻る。
/// 開けなかったときは、わかった時点で `on_error` に理由を渡す（別のスレッドから呼ぶことがある）。
pub fn open_folder(dir: &Path, on_error: impl FnOnce(String) + Send + 'static) {
    #[cfg(windows)]
    {
        // 末尾に区切りを付けて、フォルダーだとはっきりさせる
        // （同じ場所に「フォルダー名.exe」があると、そちらを実行することがあるため）。
        if let Err(e) = shell_open(dir.join("").as_os_str()) {
            on_error(e);
        }
    }
    #[cfg(not(windows))]
    {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(dir);
        run_in_background(command, on_error);
    }
}

/// ファイルを、OS の関連付けで開く。`on_error` は `open_folder` と同じ。
pub fn open_file(path: &Path, on_error: impl FnOnce(String) + Send + 'static) {
    #[cfg(windows)]
    if let Err(e) = shell_open(path.as_os_str()) {
        on_error(e);
    }
    #[cfg(not(windows))]
    {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(path);
        run_in_background(command, on_error);
    }
}

/// ウェブページを、既定のブラウザーで開く。`on_error` は `open_folder` と同じ。
pub fn open_url(url: &str, on_error: impl FnOnce(String) + Send + 'static) {
    open_file(Path::new(url), on_error);
}

/// 登録したアプリを起動する。`owner` は、OS が画面を出すときの親（Windows だけ）。
/// 起動した後の失敗は、わかった時点で `on_error` に渡す。
#[cfg(not(windows))]
pub fn launch(
    launch: &Launch,
    _app: &App,
    _owner: isize,
    on_error: impl FnOnce(String) + Send + 'static,
) -> Result<(), String> {
    match launch {
        Launch::Associated(path) => {
            let mut command = std::process::Command::new("xdg-open");
            command.arg(path);
            run_in_background(command, on_error);
            Ok(())
        }
        Launch::Run { program, params } => {
            let args: Vec<&OsStr> = match params {
                Params::Line(line) => vec![line],
                Params::List(list) => list.iter().map(|a| a.as_os_str()).collect(),
            };
            spawn(program, &args, program.parent().filter(|d| d.is_absolute()))
        }
    }
}

/// 登録したアプリを起動する。
#[cfg(windows)]
pub fn launch(
    launch: &Launch,
    app: &App,
    owner: isize,
    _on_error: impl FnOnce(String) + Send + 'static,
) -> Result<(), String> {
    use crate::apps::WindowState;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{
        SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWNORMAL,
    };
    use windows::core::{HSTRING, PCWSTR};

    let (file, params, dir) = match launch {
        // フォルダーは、末尾に区切りを付けてはっきりさせる（open_folder と同じ理由）。
        Launch::Associated(path) if path.is_dir() => (path.join(""), HSTRING::new(), None),
        Launch::Associated(path) => (path.clone(), HSTRING::new(), None),
        Launch::Run { program, params } => {
            let params = match params {
                Params::Line(line) => HSTRING::from(line.as_os_str()),
                Params::List(_) => HSTRING::new(),
            };
            let dir = program.parent().filter(|d| d.is_absolute());
            (program.clone(), params, dir)
        }
    };
    let (file, verb) = (HSTRING::from(file.as_os_str()), app.verb.trim());
    let verb = HSTRING::from(verb);
    let dir = dir.map(|d| HSTRING::from(d.as_os_str()));
    let or_null = |s: &HSTRING| match s.is_empty() {
        true => PCWSTR::null(),
        false => PCWSTR(s.as_ptr()),
    };
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: HWND(owner as *mut _),
        lpVerb: or_null(&verb),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: or_null(&params),
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), or_null),
        nShow: match app.window {
            WindowState::Normal => SW_SHOWNORMAL.0,
            WindowState::Maximized => SW_SHOWMAXIMIZED.0,
            WindowState::Minimized => SW_SHOWMINIMIZED.0,
        },
        ..Default::default()
    };
    // SAFETY: info が指す文字列は、呼び出しの間有効。
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| e.message())
}

/// プログラムを起動する。終わるのは待たない。
pub fn spawn(program: &Path, args: &[&OsStr], dir: Option<&Path>) -> Result<(), String> {
    use std::process::{Command, Stdio};

    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("{}: {e}", program.display()))?;
    // Linux では、終わったことを受け取らないと、終わったプロセスの印が残り続ける。
    if cfg!(not(windows)) {
        std::thread::spawn(move || child.wait());
    }
    Ok(())
}

/// コマンドを動かし、終わるのを別のスレッドで待つ
/// （ファイルマネージャーを閉じるまで、xdg-open が終わらない環境があるため）。
#[cfg(not(windows))]
fn run_in_background(
    mut command: std::process::Command,
    on_error: impl FnOnce(String) + Send + 'static,
) {
    use std::process::Stdio;

    let name = command.get_program().to_string_lossy().into_owned();
    std::thread::spawn(move || {
        let status = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match status {
            Ok(s) if s.success() => {}
            Ok(s) => on_error(format!("{name}: {s}")),
            Err(e) => on_error(format!("{name}: {e}")),
        }
    });
}

/// ファイル・フォルダー・URI を、Windows の関連付けで開く。
#[cfg(windows)]
pub fn shell_open(target: &std::ffi::OsStr) -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, PCWSTR, w};

    let target = HSTRING::from(target);
    // SAFETY: 文字列は呼び出しの間有効。
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &target,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // 32 以下はエラーの番号。
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecute: {}", result.0 as isize))
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use std::process::Command;
    use std::sync::mpsc::channel;

    /// コマンドを動かし、伝わったエラーを返す（成功なら None）。
    fn error_of(command: Command) -> Option<String> {
        let (tx, rx) = channel();
        run_in_background(command, move |e| tx.send(e).unwrap());
        // 成功したときは、何も送らずに送り手が消える。
        rx.recv().ok()
    }

    #[test]
    fn reports_only_failures() {
        assert_eq!(error_of(Command::new("true")), None);
        assert!(error_of(Command::new("false")).is_some());
        let missing = error_of(Command::new("no-such-command-for-test")).unwrap();
        assert!(missing.contains("no-such-command-for-test"), "{missing}");
    }
}
