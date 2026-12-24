//! 作業フォルダー（カレントディレクトリ）を、画像のフォルダーから離しておく。
//!
//! Windows は、動いているプログラムの作業フォルダーを削除させない。エクスプローラーから画像を
//! 開くと、そのフォルダーが作業フォルダーになるので、そのままでは終わるまで削除できない。
//! Linux でも、作業フォルダーのあるドライブは取り外せない。

/// 作業フォルダーを、実行ファイルのフォルダーに移す。
///
/// 起動オプションの相対パスを完全なパスにした後と、作業フォルダーを変えることがある
/// OS の画面（ファイルを選ぶ画面など）を閉じた後に呼ぶ。
pub fn leave() {
    // 移せなくても、ほかの機能には影響しない。
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let _ = std::env::set_current_dir(dir);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    /// `folder_can_be_removed_after_leaving` が、別のプロセスとして動かす。
    /// 作業フォルダーはプロセスに1つなので、ほかのテストと同じプロセスでは変えられない。
    #[test]
    #[ignore = "別のテストが、子のプロセスとして動かす"]
    fn child() {
        let mut line = String::new();
        eprintln!("started");
        std::io::stdin().read_line(&mut line).unwrap();
        super::leave();
        eprintln!("left");
        std::io::stdin().read_line(&mut line).unwrap();
    }

    #[test]
    fn folder_can_be_removed_after_leaving() {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("images");
        std::fs::create_dir(&dir).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "work_dir::tests::child", "--ignored"])
            .arg("--nocapture")
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stderr.take().unwrap()).lines();
        let mut wait_for = |text: &str| assert!(output.any(|l| l.unwrap() == text), "no {text}");

        wait_for("started");
        // 離れる前は、Windows では使用中になる（このテストが、起きていたことを再現している印）。
        #[cfg(windows)]
        assert!(std::fs::remove_dir(&dir).is_err());
        writeln!(input).unwrap();
        wait_for("left");
        std::fs::remove_dir(&dir).unwrap();
        writeln!(input).unwrap();
        assert!(child.wait().unwrap().success());
    }
}
