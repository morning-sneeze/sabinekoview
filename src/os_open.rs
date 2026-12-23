//! フォルダーや設定の画面を、OSの標準の仕組みで開く。
//! Windows は ShellExecute、Linux は xdg-open（どちらも、ふだん使うファイルマネージャーなどが開く）。

use std::path::Path;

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
