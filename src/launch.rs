//! 起動オプション（シート No.193〜No.197）と、もう1つ起動する機能（No.45・No.46）。
//!
//! 書き方は MassiGra と同じ：`/slide`、`/getclip`、`/blank`、`/newwnd`、`/user=名前`。

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::source;

const SLIDE: &str = "/slide";
const CLIPBOARD: &str = "/getclip";
const BLANK: &str = "/blank";
const NEW_WINDOW: &str = "/newwnd";
const USER: &str = "/user=";

/// `/user=名前` の設定を入れるフォルダー（実行ファイルのフォルダーの中）。
const USER_FOLDER: &str = "user";

/// コマンドラインで指定されたこと。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// 開くファイル、フォルダー、書庫（書庫の中のパスも）。
    pub path: Option<PathBuf>,
    /// 自動スライドを始める。
    pub slide: bool,
    /// クリップボードの画像を開く。
    pub clipboard: bool,
    /// 何も開かない（前回終わったときのファイルも開かない）。
    pub blank: bool,
    /// 多重起動しない設定でも、別に起動する。
    pub new_window: bool,
    /// 使う設定の名前。
    pub user: Option<String>,
    /// フォルダーの名前に使えない、設定の名前。
    pub bad_user: Option<String>,
}

impl Options {
    pub fn from_args() -> Self {
        Self::parse(std::env::args_os().skip(1), |p| {
            p.exists() || source::is_on_disk(p)
        })
    }

    /// `exists` は、そのパスで開けるものがあるか。`/` で始まるものは、Linux ではパスかもしれない。
    fn parse(args: impl Iterator<Item = OsString>, exists: impl Fn(&Path) -> bool) -> Self {
        let mut options = Self::default();
        for arg in args {
            let text = arg.to_string_lossy();
            if !text.starts_with('/') || exists(Path::new(&arg)) {
                // 隣や親のフォルダーをたどれるよう、完全なパスにする。
                let path = PathBuf::from(&arg);
                let path = std::path::absolute(&path).unwrap_or(path);
                options.path.get_or_insert(path);
                continue;
            }
            match text.to_ascii_lowercase().as_str() {
                SLIDE => options.slide = true,
                CLIPBOARD => options.clipboard = true,
                BLANK => options.blank = true,
                NEW_WINDOW => options.new_window = true,
                lower if lower.starts_with(USER) => {
                    let name = text[USER.len()..].trim().trim_matches('"').to_owned();
                    match is_folder_name(&name) {
                        true => options.user = Some(name),
                        false => options.bad_user = Some(name),
                    }
                }
                _ => {}
            }
        }
        if options.blank || options.clipboard {
            options.path = None;
        }
        options
    }

    /// 設定などを置くフォルダー。`exe_dir` は実行ファイルのフォルダー。
    pub fn settings_dir(&self, exe_dir: &Path) -> PathBuf {
        match &self.user {
            Some(name) => exe_dir.join(USER_FOLDER).join(name),
            None => exe_dir.to_path_buf(),
        }
    }
}

/// どの OS でもフォルダーの名前にできるか。ほかのフォルダーを指すものも断る。
fn is_folder_name(name: &str) -> bool {
    const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];
    let stem = name.split('.').next().unwrap_or("").to_ascii_lowercase();
    let is_port = |s: &str| {
        let digit = s.strip_prefix("com").or(s.strip_prefix("lpt"));
        digit.is_some_and(|d| d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()))
    };
    !name.is_empty()
        && name.chars().count() <= 64
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !name.contains(|c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c))
        && !RESERVED.contains(&stem.as_str())
        && !is_port(&stem)
}

/// 今使っている設定の名前。もう1つ起動するときに、同じ設定を使わせる。
static USER_NAME: OnceLock<String> = OnceLock::new();

pub fn remember_user(options: &Options) {
    if let Some(name) = &options.user {
        let _ = USER_NAME.set(name.clone());
    }
}

/// もう1つ起動して、開くもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewWindow<'a> {
    Blank,
    File(&'a Path),
    Clipboard,
}

/// もう1つ起動する。
pub fn open_window(what: NewWindow) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let user = USER_NAME.get().map(|name| format!("{USER}{name}"));
    let mut args: Vec<&OsStr> = vec![OsStr::new(NEW_WINDOW)];
    args.extend(user.as_deref().map(OsStr::new));
    args.push(match what {
        NewWindow::Blank => OsStr::new(BLANK),
        NewWindow::File(path) => path.as_os_str(),
        NewWindow::Clipboard => OsStr::new(CLIPBOARD),
    });
    crate::os_open::spawn(&exe, &args, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Options {
        let exists = |p: &Path| p == Path::new("/tmp/a.png");
        Options::parse(args.iter().map(OsString::from), exists)
    }

    #[test]
    fn options_and_paths() {
        let o = parse(&["/slide", "/NewWnd", "/tmp/a.png", "/other"]);
        assert!(o.slide && o.new_window && !o.clipboard && !o.blank);
        assert!(o.path.unwrap().ends_with("tmp/a.png"));
        assert_eq!(parse(&["/unknown"]), Options::default());
        // 名前だけのファイルは、無くても開こうとする（無いことを知らせるため）。
        assert!(parse(&["b.png"]).path.unwrap().is_absolute());
        assert_eq!(parse(&["/blank", "b.png"]).path, None);
        assert_eq!(parse(&["b.png", "/getclip"]).path, None);
    }

    #[test]
    fn user_names_stay_inside_the_folder() {
        let o = parse(&["/user=家族 1"]);
        assert_eq!(o.user.as_deref(), Some("家族 1"));
        let dir = Path::new("app");
        assert_eq!(o.settings_dir(dir), dir.join("user").join("家族 1"));
        assert_eq!(parse(&[]).settings_dir(dir), dir);
        for bad in ["", "..", "a/b", r"a\b", "c:", "a.", "NUL", "com1.x", ".x"] {
            let o = parse(&[&format!("/user={bad}")]);
            assert_eq!((o.user, o.bad_user.as_deref()), (None, Some(bad)));
        }
    }
}
