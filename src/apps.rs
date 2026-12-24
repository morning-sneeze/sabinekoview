//! 「他のアプリで開く」に登録したアプリ（シート No.48・No.49・No.113・No.115）。

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::I18n;

/// 登録できる数。
pub const APPS: usize = 9;
/// ファイルパスとフォルダーパスに置き換える印。
const FILE_MARK: &str = "($f)";
const FOLDER_MARK: &str = "($d)";

/// アプリに渡すもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Send {
    Nothing,
    #[default]
    File,
    Folder,
}

/// アプリのウィンドウの出し方（Windows だけ）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowState {
    #[default]
    Normal,
    Maximized,
    Minimized,
}

/// 登録した1つのアプリ。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct App {
    /// メニューに出す名前。空ならメニューに出さない。
    pub name: String,
    /// 実行ファイル。`"` で囲めば、後ろにオプションを書ける。空なら OS の関連付けで開く。
    pub command: String,
    pub send: Send,
    pub exit_after: bool,
    pub window: WindowState,
    /// 関連付けで開くときの動作（「edit」など。Windows だけ）。
    pub verb: String,
    /// メニューで、下に区切りを出す。
    pub separator: bool,
    /// 書庫の中のファイルのとき、ファイルのパスに中のパスも付ける（外すと、書庫のパスを渡す）。
    pub inner_path: bool,
    /// 書庫の中のファイルのとき、フォルダーのパスとして書庫のパスを渡す
    /// （外すと、書庫のあるフォルダー）。
    pub archive_as_folder: bool,
}

/// `i` 番目（0 から）の初期状態。8 は今のファイル、9 は今のフォルダーを、関連付けで開く。
fn initial(i: usize, i18n: &I18n) -> App {
    let (key, send) = match i {
        7 => ("apps-current-file", Send::File),
        8 => ("apps-current-folder", Send::Folder),
        _ => return App::default(),
    };
    App {
        name: i18n.tr(key),
        send,
        ..App::default()
    }
}

/// 登録の一覧。設定に無い番号は、初期状態にする。
pub fn all(saved: &[App], i18n: &I18n) -> [App; APPS] {
    std::array::from_fn(|i| saved.get(i).cloned().unwrap_or_else(|| initial(i, i18n)))
}

/// 設定に入れる形。どれも初期状態なら空にして、表示言語を変えたときに名前も変わるようにする。
pub fn to_saved(apps: &[App; APPS], i18n: &I18n) -> Vec<App> {
    if *apps == all(&[], i18n) {
        return Vec::new();
    }
    apps.to_vec()
}

/// 起動のしかた。
#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    Run {
        program: PathBuf,
        params: Params,
    },
    /// OS の関連付けで開く。
    Associated(PathBuf),
}

/// アプリに渡す引数。
#[derive(Debug, PartialEq, Eq)]
pub enum Params {
    /// Windows：1つの文字列のまま渡す。
    #[cfg_attr(not(windows), allow(dead_code))]
    Line(OsString),
    /// それ以外：1つずつに分けて渡す。
    #[cfg_attr(windows, allow(dead_code))]
    List(Vec<OsString>),
}

impl App {
    /// `"実行ファイル" オプション` を分ける。オプションが無ければ空。
    fn split_command(&self) -> (&str, &str) {
        let command = self.command.trim();
        if let Some((program, options)) = command.strip_prefix('"').and_then(|s| s.split_once('"'))
        {
            return (program.trim(), options.trim());
        }
        (command.trim_matches('"'), "")
    }

    /// 実行ファイル。オプションは含まない。
    pub fn program(&self) -> &str {
        self.split_command().0
    }

    /// 表示中のファイルが無いと起動できないか。
    pub fn needs_file(&self) -> bool {
        match self.split_command() {
            (_, "") => self.send != Send::Nothing,
            (_, options) => options.contains(FILE_MARK) || options.contains(FOLDER_MARK),
        }
    }

    /// 起動のしかたを決める。何も起動できなければ None。
    /// `archive` は、`file` が書庫の中にあるときの、その書庫。
    /// `exe_dir` は、相対パスの基点にする SabiNekoView のフォルダー。
    pub fn launch(
        &self,
        file: Option<&Path>,
        archive: Option<&Path>,
        exe_dir: &Path,
        windows: bool,
    ) -> Option<Launch> {
        if self.needs_file() && file.is_none() {
            return None;
        }
        let on_disk = archive.or(file).unwrap_or(Path::new(""));
        let file = file.filter(|_| self.inner_path).unwrap_or(on_disk);
        let folder = archive.filter(|_| self.archive_as_folder);
        let folder = folder.unwrap_or_else(|| on_disk.parent().unwrap_or(Path::new("")));
        let sent = match self.send {
            Send::Nothing => None,
            Send::File => Some(file),
            Send::Folder => Some(folder),
        };
        let (program, options) = self.split_command();
        if program.is_empty() {
            return sent.map(|p| Launch::Associated(p.to_path_buf()));
        }
        // 相対パスは exe_dir から。そこに無ければそのまま渡し、OS に探してもらう（PATH など）。
        let beside = exe_dir.join(program);
        let program = if beside.exists() {
            beside
        } else {
            PathBuf::from(program)
        };
        let params = match (options, windows) {
            ("", true) => Params::Line(sent.map(|p| quote(p.as_os_str())).unwrap_or_default()),
            ("", false) => {
                Params::List(sent.map(|p| p.as_os_str().to_owned()).into_iter().collect())
            }
            (_, true) => Params::Line(fill(options, file, folder, true)),
            (_, false) => Params::List(
                split_words(options)
                    .iter()
                    .map(|w| fill(w, file, folder, false))
                    .collect(),
            ),
        };
        Some(Launch::Run { program, params })
    }
}

/// Windows の引数として `"` で囲む。
fn quote(text: &OsStr) -> OsString {
    let mut quoted = OsString::from("\"");
    quoted.push(text);
    if ends_with_backslash(text) {
        quoted.push("\\");
    }
    quoted.push("\"");
    quoted
}

/// `"D:\"` のように閉じると、最後の `"` が文字として扱われてしまう。`\` を重ねれば閉じられる。
fn ends_with_backslash(text: &OsStr) -> bool {
    text.as_encoded_bytes().last() == Some(&b'\\')
}

/// `($f)` と `($d)` を置き換える。
fn fill(template: &str, file: &Path, folder: &Path, windows: bool) -> OsString {
    let mut filled = OsString::new();
    let mut rest = template;
    while let Some(at) = rest.find("($") {
        let (before, from) = rest.split_at(at);
        filled.push(before);
        let (path, mark) = if from.starts_with(FILE_MARK) {
            (file, FILE_MARK)
        } else if from.starts_with(FOLDER_MARK) {
            (folder, FOLDER_MARK)
        } else {
            filled.push("($");
            rest = &from[2..];
            continue;
        };
        rest = &from[mark.len()..];
        filled.push(path);
        if windows && rest.starts_with('"') && ends_with_backslash(path.as_os_str()) {
            filled.push("\\");
        }
    }
    filled.push(rest);
    filled
}

/// 空白で分ける。`"` で囲んだ中の空白では分けない。
fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            c if c.is_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(command: &str, send: Send) -> App {
        App {
            command: command.into(),
            send,
            ..App::default()
        }
    }

    fn params(app: &App, file: &str, windows: bool) -> Params {
        match app.launch(Some(Path::new(file)), None, Path::new("/none"), windows) {
            Some(Launch::Run { params, .. }) => params,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn files_in_archives() {
        let archive = Path::new("/a/b.zip");
        let file = archive.join("1/c.png");
        let send = |app: App| match app.launch(Some(&file), Some(archive), archive, false) {
            Some(Launch::Associated(path)) => path,
            other => panic!("{other:?}"),
        };
        let (path, folder) = (app("", Send::File), app("", Send::Folder));
        assert_eq!(send(path.clone()), archive);
        assert_eq!(send(folder.clone()), Path::new("/a"));
        let inner_path = true;
        assert_eq!(send(App { inner_path, ..path }), file);
        let archive_as_folder = true;
        let folder = App {
            archive_as_folder,
            ..folder
        };
        assert_eq!(send(folder), archive);
    }

    #[test]
    fn an_empty_command_uses_the_association() {
        let file = Some(Path::new("/a/b.png"));
        let launch = |send| app(" ", send).launch(file, None, Path::new("/"), false);
        assert_eq!(
            launch(Send::File),
            Some(Launch::Associated("/a/b.png".into()))
        );
        assert_eq!(launch(Send::Folder), Some(Launch::Associated("/a".into())));
        assert_eq!(launch(Send::Nothing), None);
    }

    #[test]
    fn the_path_is_sent_without_options() {
        let a = app("/my apps/paint", Send::File);
        assert_eq!(
            params(&a, "/a b/c.png", false),
            Params::List(vec!["/a b/c.png".into()])
        );
        assert_eq!(
            params(&a, "/a b/c.png", true),
            Params::Line("\"/a b/c.png\"".into())
        );
        let nothing = app("/paint", Send::Nothing);
        assert_eq!(params(&nothing, "/a", false), Params::List(vec![]));
        assert!(!nothing.needs_file());
        assert!(a.needs_file());
        assert_eq!(a.launch(None, None, Path::new("/"), false), None);
    }

    #[test]
    fn options_replace_what_is_sent() {
        let a = app(r#""/x y/app" /o "($f)" --dir=($d) ($x)"#, Send::Folder);
        let list = ["/o", "/a b/c.png", "--dir=/a b", "($x)"].map(OsString::from);
        assert_eq!(params(&a, "/a b/c.png", false), Params::List(list.into()));
        let line = r#"/o "/a b/c.png" --dir=/a b ($x)"#;
        assert_eq!(params(&a, "/a b/c.png", true), Params::Line(line.into()));
        match a.launch(Some(Path::new("/c")), None, Path::new("/none"), false) {
            Some(Launch::Run { program, .. }) => assert_eq!(program, Path::new("/x y/app")),
            other => panic!("{other:?}"),
        }
        assert!(!app(r#""/app" /new"#, Send::File).needs_file());
    }

    #[test]
    fn a_trailing_backslash_does_not_swallow_the_quote() {
        assert_eq!(quote(OsStr::new(r"D:\")), r#""D:\\""#);
        let filled = fill(r#""($d)" ($d)"#, Path::new("x"), Path::new(r"D:\"), true);
        assert_eq!(filled, r#""D:\\" D:\"#);
    }

    #[test]
    fn relative_programs_start_from_our_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tool"), "").unwrap();
        let program = |name| match app(name, Send::Nothing).launch(None, None, dir.path(), false) {
            Some(Launch::Run { program, .. }) => program,
            other => panic!("{other:?}"),
        };
        assert_eq!(program("tool"), dir.path().join("tool"));
        assert_eq!(program("gimp"), Path::new("gimp"));
    }

    #[test]
    fn untouched_apps_are_not_saved() {
        let i18n = I18n::new(crate::i18n::Language::En);
        let mut apps = all(&[], &i18n);
        assert!(apps[0].name.is_empty() && !apps[7].name.is_empty());
        assert_eq!(to_saved(&apps, &i18n), []);
        apps[0].name = "x".into();
        assert_eq!(all(&to_saved(&apps, &i18n), &i18n), apps);
    }

    #[test]
    fn cleared_apps_stay_empty() {
        #[derive(Serialize, Deserialize)]
        struct Saved {
            apps: Vec<App>,
        }
        let i18n = I18n::new(crate::i18n::Language::En);
        let mut apps = all(&[], &i18n);
        apps[7] = App::default();
        apps[8] = App::default();
        let saved = Saved {
            apps: to_saved(&apps, &i18n),
        };
        let read: Saved = toml::from_str(&toml::to_string(&saved).unwrap()).unwrap();
        assert_eq!(all(&read.apps, &i18n), apps);
    }
}
