//! 設定としおりの書き出しと読み込み。書き出すファイルの形は、設定ファイルにしおりを足したもの。

use std::path::{Path, PathBuf};

use serde::{Serialize, de::DeserializeOwned};
use toml::{Table, Value};

use crate::app_info;
use crate::bookmarks::Bookmark;
use crate::settings::Settings;

/// このPCだけのもの。書き出すファイルには入れず、読み込んでも今の値のままにする。
/// ウィンドウの位置と状態、描いたときに覚えるバーの高さ、見ていたファイルとフォルダー。
const LOCAL: [&str; 17] = [
    "window_width",
    "window_height",
    "window_x",
    "window_y",
    "window_outer_width",
    "window_outer_height",
    "window_scale",
    "window_maximized",
    "window_fullscreen",
    "menu_bar_height",
    "toolbar_height",
    "status_bar_height",
    "last_file",
    "history",
    "files.move_to.folder",
    "files.copy_to.folder",
    "save.folder",
];

/// 設定のファイルとして読む大きさの上限（バイト）。
const MAX_FILE_SIZE: u64 = 16 * 1024 * 1024;

/// しおりの項目の名前。しおりのファイルと同じ形で入れる。
const BOOKMARKS: &str = "bookmark";
/// 控えだけに入れる、読み込みで足したしおりの場所。
const ADDED_BOOKMARKS: &str = "added_bookmarks";

/// 読み込んだもの。
#[derive(Debug, PartialEq)]
pub struct Contents {
    pub settings: Settings,
    pub bookmarks: Vec<Bookmark>,
    /// 控えのとき、読み込みで足したしおり。元に戻すときに外す。
    pub added_bookmarks: Vec<PathBuf>,
}

/// 読み込めなかった理由。
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// 設定のファイルではない。
    NotSettings,
    Other(String),
}

/// このPCで見つからないもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    FontFile(String),
    FontFamily(String),
    App { name: String, program: String },
    Folder(String),
}

/// 書き出すファイルの、はじめに入れておく名前。
pub fn file_name() -> String {
    format!("{}-settings.toml", app_info::APP_ID)
}

/// 読み込む前の設定を控えておくファイル。
pub fn backup_path(settings_path: &Path) -> PathBuf {
    settings_path.with_file_name(format!("{}-before-import.toml", app_info::APP_ID))
}

fn table_of(settings: &Settings) -> Result<Table, String> {
    Table::try_from(settings).map_err(|e| e.to_string())
}

/// `files.move_to.folder` のような名前の値を取り出す。
fn take(table: &mut Table, path: &str) -> Option<Value> {
    match path.split_once('.') {
        None => table.remove(path),
        Some((head, rest)) => take(table.get_mut(head)?.as_table_mut()?, rest),
    }
}

fn put(table: &mut Table, path: &str, value: Value) {
    match path.split_once('.') {
        None => {
            table.insert(path.to_owned(), value);
        }
        Some((head, rest)) => {
            let inner = table
                .entry(head)
                .or_insert_with(|| Value::Table(Table::new()));
            if let Some(inner) = inner.as_table_mut() {
                put(inner, rest, value);
            }
        }
    }
}

/// 書き出すファイルの中身。
pub fn export(settings: &Settings, bookmarks: &[Bookmark]) -> Result<String, String> {
    let mut table = table_of(settings)?;
    for path in LOCAL {
        take(&mut table, path);
    }
    write(table, BOOKMARKS, bookmarks)
}

/// 読み込む前の控えの中身。`added` は、これから足すしおり。
pub fn backup(settings: &Settings, added: &[Bookmark]) -> Result<String, String> {
    let added: Vec<_> = added.iter().map(|b| &b.path).collect();
    write(table_of(settings)?, ADDED_BOOKMARKS, &added)
}

fn write<T: Serialize>(mut table: Table, key: &str, items: &[T]) -> Result<String, String> {
    if !items.is_empty() {
        let items = Value::try_from(items).map_err(|e| e.to_string())?;
        table.insert(key.to_owned(), items);
    }
    toml::to_string_pretty(&table).map_err(|e| e.to_string())
}

/// 項目を取り出して読む。無ければ空にする。
fn take_list<T: DeserializeOwned>(table: &mut Table, key: &str) -> Result<Vec<T>, Failure> {
    match table.remove(key) {
        Some(value) => value
            .try_into()
            .map_err(|e: toml::de::Error| Failure::Other(e.message().to_owned())),
        None => Ok(Vec::new()),
    }
}

/// 書き出したファイルか、設定ファイルそのものを読む。このPCだけのものは、`current` のままにする。
/// ファイルに無い項目は、初期値にする（前の版で書き出したファイルには、新しい項目が無い）。
pub fn import(text: &str, current: &Settings) -> Result<Contents, Failure> {
    let mut table: Table = toml::from_str(text).map_err(|_| Failure::NotSettings)?;
    // ほかの用途の TOML を読んで、すべてを初期値にしてしまわないようにする。
    let known = table_of(&Settings::default()).map_err(Failure::Other)?;
    if !table.keys().any(|k| known.contains_key(k)) {
        return Err(Failure::NotSettings);
    }
    let bookmarks = take_list(&mut table, BOOKMARKS)?;
    let added_bookmarks = take_list(&mut table, ADDED_BOOKMARKS)?;
    let mut now = table_of(current).map_err(Failure::Other)?;
    for path in LOCAL {
        take(&mut table, path);
        if let Some(value) = take(&mut now, path) {
            put(&mut table, path, value);
        }
    }
    let read = table.try_into::<Settings>();
    let mut settings = read.map_err(|e| Failure::Other(e.message().to_owned()))?;
    settings.manga.drop_old_fill_color();
    Ok(Contents {
        settings,
        bookmarks,
        added_bookmarks,
    })
}

pub fn read(path: &Path, current: &Settings) -> Result<Contents, Failure> {
    // 画像などを選んだときに、大きいファイルを読み込まない。
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_FILE_SIZE) {
        return Err(Failure::NotSettings);
    }
    let text = std::fs::read_to_string(path).map_err(|e| match e.kind() {
        // 文字のファイルではない。
        std::io::ErrorKind::InvalidData => Failure::NotSettings,
        _ => Failure::Other(e.to_string()),
    })?;
    import(&text, current)
}

/// 設定にある場所や名前のうち、このPCに無いもの。フォルダーを調べるのに時間がかかることがあるので、
/// 裏のスレッドで呼ぶ。
pub fn missing(settings: &Settings, families: impl FnOnce() -> Vec<String>) -> Vec<Missing> {
    let mut missing = Vec::new();
    if let Some(file) = &settings.font_file
        && !file.is_file()
    {
        missing.push(Missing::FontFile(file.display().to_string()));
    }
    if let Some(family) = &settings.font_family
        && !families().contains(family)
    {
        missing.push(Missing::FontFamily(family.clone()));
    }
    for app in &settings.apps {
        let program = app.program();
        if is_full_path(program) && !Path::new(program).exists() {
            missing.push(Missing::App {
                name: app.name.clone(),
                program: program.to_owned(),
            });
        }
    }
    let transfers = [&settings.files.move_to, &settings.files.copy_to];
    for folder in transfers.iter().flat_map(|t| &t.registered) {
        let folder = folder.trim();
        let found = Missing::Folder(folder.to_owned());
        // 相対パスは、表示中のファイルのフォルダーから数えるので、調べない。
        if is_full_path(folder) && !Path::new(folder).is_dir() && !missing.contains(&found) {
            missing.push(found);
        }
    }
    missing
}

/// ほかの OS の書き方のものも、フルパスとみなす。
fn is_full_path(path: &str) -> bool {
    let drive = path.as_bytes().get(1) == Some(&b':');
    drive || path.starts_with(['/', '\\'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::App;
    use crate::settings::LanguageSetting;

    fn used() -> Settings {
        let mut s = Settings {
            language: LanguageSetting::En,
            window_x: Some(12.0),
            window_width: 777.0,
            history: vec!["/home/me/secret.png".into()],
            last_file: Some("/home/me/secret.png".into()),
            skip_count: 33,
            ..Settings::default()
        };
        s.files.move_to.folder = "/home/me/secret".into();
        s.files.move_to.registered = vec!["/home/me/registered".into()];
        s.save.folder = Some("/home/me/secret".into());
        s.input.keys.insert("jump".into(), vec!["X".into()]);
        s
    }

    #[test]
    fn local_things_stay_on_their_own_pc() {
        let text = export(&used(), &[]).unwrap();
        assert!(!text.contains("secret") && !text.contains("777"), "{text}");
        let current = Settings {
            window_width: 900.0,
            history: vec!["/b.png".into()],
            skip_count: 5,
            ..Settings::default()
        };
        let new = import(&text, &current).unwrap().settings;
        assert_eq!(new.skip_count, 33);
        assert_eq!(new.language, LanguageSetting::En);
        assert_eq!(new.input.keys, used().input.keys);
        assert_eq!(new.files.move_to.registered, ["/home/me/registered"]);
        assert_eq!(new.window_width, 900.0);
        assert_eq!(new.window_x, None);
        assert_eq!(new.history, current.history);
        assert_eq!(new.files.move_to.folder, "");
    }

    /// 名前を変えたときに、書き出すものに混ざらないように。
    #[test]
    fn local_names_exist() {
        let mut s = used();
        s.window_y = Some(1.0);
        s.files.copy_to.folder = "a".into();
        let mut table = table_of(&s).unwrap();
        for path in LOCAL {
            assert!(take(&mut table, path).is_some(), "{path}");
        }
    }

    #[test]
    fn everything_else_survives_a_round_trip() {
        let s = used();
        let text = export(&s, &[]).unwrap();
        assert_eq!(import(&text, &s).unwrap().settings, s);
        // 設定ファイルそのものも読める。
        let text = toml::to_string(&s).unwrap();
        let read = import(&text, &s).unwrap();
        assert_eq!(read.settings, s);
        assert!(read.bookmarks.is_empty() && read.added_bookmarks.is_empty());
    }

    #[test]
    fn bookmarks_go_along() {
        let s = used();
        let bookmarks = [Bookmark {
            name: "続き".into(),
            path: "/a.zip/2.png".into(),
        }];
        let read = import(&export(&s, &bookmarks).unwrap(), &s).unwrap();
        assert_eq!(read.settings, s);
        assert_eq!(read.bookmarks, bookmarks);
        // 控えには、外すものだけを書く。
        let read = import(&backup(&s, &bookmarks).unwrap(), &s).unwrap();
        assert_eq!(read.settings, s);
        assert!(read.bookmarks.is_empty());
        assert_eq!(read.added_bookmarks, [PathBuf::from("/a.zip/2.png")]);
        // しおりのファイルそのものは、設定ではない。
        let only = "[[bookmark]]\nname = \"a\"\npath = \"/a.png\"\n";
        assert_eq!(import(only, &s), Err(Failure::NotSettings));
        let broken = import("skip_count = 1\nbookmark = 3", &s);
        assert!(matches!(broken, Err(Failure::Other(_))));
    }

    #[test]
    fn other_files_are_refused() {
        let s = Settings::default();
        for text in ["", "a = 1", "[package]\nname = \"x\"\n", "not toml"] {
            assert_eq!(import(text, &s), Err(Failure::NotSettings), "{text}");
        }
        let wrong = import("skip_count = \"x\"", &s);
        assert!(matches!(wrong, Err(Failure::Other(_))));
        let dir = tempfile::tempdir().unwrap();
        let picture = dir.path().join("a.png");
        std::fs::write(&picture, [0x89, 0xff, 0xfe]).unwrap();
        assert_eq!(read(&picture, &s), Err(Failure::NotSettings));
    }

    #[test]
    fn missing_places_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        let here = dir.path().display().to_string();
        let mut s = Settings {
            font_file: Some(dir.path().join("none.ttf")),
            font_family: Some("Gone".into()),
            ..Settings::default()
        };
        let gone = format!("{here}/gone");
        s.files.move_to.registered = vec![here.clone(), "sub".into(), gone.clone(), String::new()];
        s.files.copy_to.registered = vec![gone.clone()];
        let app = |command: String| App {
            name: "app".into(),
            command,
            ..App::default()
        };
        let program = format!("{here}/app");
        // 名前だけのものは、OS が探すので調べない。
        s.apps = vec![
            app(format!("\"{program}\" -x")),
            app("gimp".into()),
            app(here),
        ];
        let font = dir.path().join("none.ttf").display().to_string();
        assert_eq!(
            missing(&s, || vec!["Here".into()]),
            [
                Missing::FontFile(font),
                Missing::FontFamily("Gone".into()),
                Missing::App {
                    name: "app".into(),
                    program
                },
                Missing::Folder(gone),
            ]
        );
        assert!(missing(&Settings::default(), || unreachable!()).is_empty());
    }
}
