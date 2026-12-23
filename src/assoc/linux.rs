//! Linux の関連付け：freedesktop.org の決まりに従い、使う人のフォルダーだけに書く。
//!
//! - `~/.local/share/applications/` に .desktop ファイルを置くと、「別のアプリで開く」に出る。
//! - `~/.config/mimeapps.list` に書くと、既定のアプリになる。

use std::path::{Path, PathBuf};

use super::{EXTENSIONS, Status};
use crate::app_info::{APP_ID, APP_NAME};

/// 拡張子の、ファイルの種類（MIME タイプ）。環境によって呼び名が違うものは、両方。
pub fn mime_types(ext: &str) -> &'static [&'static str] {
    match ext {
        "bmp" | "dib" => &["image/bmp"],
        "gif" => &["image/gif"],
        "jpg" | "jpeg" | "jpe" | "jfif" => &["image/jpeg"],
        "png" => &["image/png"],
        "apng" => &["image/apng"],
        "webp" => &["image/webp"],
        "jxl" => &["image/jxl"],
        "svg" => &["image/svg+xml"],
        "svgz" => &["image/svg+xml-compressed"],
        "zip" => &["application/zip"],
        "cbz" => &["application/vnd.comicbook+zip", "application/x-cbz"],
        "7z" => &["application/x-7z-compressed"],
        "cb7" => &["application/x-cb7"],
        "tar" => &["application/x-tar"],
        "cbt" => &["application/x-cbt"],
        "tgz" => &["application/x-compressed-tar"],
        "tbz2" => &[
            "application/x-bzip2-compressed-tar",
            "application/x-bzip-compressed-tar",
        ],
        "txz" => &["application/x-xz-compressed-tar"],
        _ => &[],
    }
}

fn types_of(extensions: &[&str]) -> Vec<&'static str> {
    let mut types: Vec<&str> = Vec::new();
    for t in extensions.iter().flat_map(|e| mime_types(e)) {
        if !types.contains(t) {
            types.push(t);
        }
    }
    types
}

fn desktop_name() -> String {
    format!("{APP_ID}.desktop")
}

/// .desktop ファイルの `Exec` に書く形。
fn exec_line(exe: &Path) -> String {
    let mut quoted = String::from("\"");
    for c in exe.to_string_lossy().chars() {
        match c {
            '%' => quoted.push_str("%%"),
            // 引用の中の `\` と、ファイルの書き方としての `\` の、2回分。
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str(r"\\");
                quoted.push(c);
            }
            c => quoted.push(c),
        }
    }
    quoted + "\" %f"
}

fn desktop_file(exe: &Path, icon: &Path, types: &[&str]) -> String {
    let list: String = types.iter().map(|t| format!("{t};")).collect();
    format!(
        "[Desktop Entry]\nType=Application\nName={APP_NAME}\nGenericName=Image Viewer\n\
         GenericName[ja]=画像ビューアー\nExec={}\nIcon={}\nTerminal=false\n\
         Categories=Graphics;Viewer;\nStartupWMClass={APP_ID}\nMimeType={list}\n",
        exec_line(exe),
        icon.to_string_lossy().replace('\\', r"\\"),
    )
}

/// `text` の中の、`key=` の値。
fn value_of<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
}

const DEFAULT: &str = "[Default Applications]";

/// mimeapps.list の中で、このアプリが既定（先頭）になっている種類。
fn defaults(text: &str) -> Vec<String> {
    let mut section = "";
    let mut found = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        } else if section == DEFAULT
            && let Some((mime, apps)) = line.split_once('=')
            && apps.split(';').next().map(str::trim) == Some(&desktop_name())
        {
            found.push(mime.trim().to_owned());
        }
    }
    found
}

/// mimeapps.list から、このアプリをすべて外す。ほかのアプリの行と注釈はそのまま残す。
fn without_us(text: &str) -> String {
    let us = desktop_name();
    let mut out = String::new();
    for line in text.lines() {
        match line.split_once('=') {
            Some((mime, apps)) if apps.split(';').any(|a| a.trim() == us) => {
                let left = apps.split(';').map(str::trim);
                let left: Vec<_> = left.filter(|a| !a.is_empty() && *a != us).collect();
                if !left.is_empty() {
                    out += &format!("{mime}={};\n", left.join(";"));
                }
            }
            _ => {
                out += line;
                out.push('\n');
            }
        }
    }
    out
}

/// このアプリを、`types` の既定にする。前の既定は、その次に残す（外したときに元に戻るように）。
fn with_defaults(text: &str, types: &[&str]) -> String {
    let text = without_us(text);
    let us = desktop_name();
    let mut left = types.to_vec();
    let mut lines: Vec<String> = Vec::new();
    let mut inside = false;
    let mut end = None;
    for line in text.lines() {
        if line.trim().starts_with('[') {
            inside = line.trim() == DEFAULT;
        }
        let mut line = line.to_owned();
        if inside {
            if let Some((mime, apps)) = line.split_once('=')
                && let Some(i) = left.iter().position(|t| *t == mime.trim())
            {
                let mime = left.remove(i);
                line = format!("{mime}={us};{}", apps.trim());
            }
            if !line.trim().is_empty() {
                end = Some(lines.len() + 1);
            }
        }
        lines.push(line);
    }
    let end = end.unwrap_or_else(|| {
        lines.push(DEFAULT.to_owned());
        lines.len()
    });
    let new = left.iter().map(|t| format!("{t}={us};"));
    lines.splice(end..end, new);
    lines.join("\n") + "\n"
}

/// 書く場所。
struct Places {
    /// `~/.local/share`
    data: PathBuf,
    /// `~/.config`
    config: PathBuf,
}

impl Places {
    fn of_user() -> Result<Self, String> {
        let dir = |name: &str, below_home: &str| {
            let set = std::env::var_os(name).map(PathBuf::from);
            // 決まりでは、完全なパスでないものは無いとみなす。
            set.filter(|p| p.is_absolute())
                .or_else(|| Some(std::env::home_dir()?.join(below_home)))
                .ok_or_else(|| "no home folder".to_owned())
        };
        Ok(Self {
            data: dir("XDG_DATA_HOME", ".local/share")?,
            config: dir("XDG_CONFIG_HOME", ".config")?,
        })
    }

    fn desktop(&self) -> PathBuf {
        self.data.join("applications").join(desktop_name())
    }

    fn icon(&self) -> PathBuf {
        let dir = self.data.join("icons/hicolor/256x256/apps");
        dir.join(format!("{APP_ID}.png"))
    }

    fn mimeapps(&self) -> PathBuf {
        let path = self.config.join("mimeapps.list");
        // 別の場所へのリンクにしている人のために、リンクの先を書き換える。
        path.canonicalize().unwrap_or(path)
    }

    fn read_mimeapps(&self) -> Result<String, String> {
        match std::fs::read_to_string(self.mimeapps()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            result => result.map_err(|e| format!("mimeapps.list: {e}")),
        }
    }

    fn write_mimeapps(&self, old: &str, new: &str) -> Result<(), String> {
        if old == new {
            return Ok(());
        }
        write(&self.mimeapps(), new.as_bytes())
    }

    fn status(&self, exe: &Path) -> Status {
        let text = std::fs::read_to_string(self.desktop()).unwrap_or_default();
        let types: Vec<&str> = value_of(&text, "MimeType")
            .map(|v| v.split(';').collect())
            .unwrap_or_default();
        let registered = |ext: &&str| mime_types(ext).iter().all(|t| types.contains(t));
        Status {
            registered: EXTENSIONS.iter().map(registered).collect(),
            other_exe: value_of(&text, "Exec").is_some_and(|v| v != exec_line(exe)),
        }
    }

    fn register(&self, exe: &Path, extensions: &[&str]) -> Result<(), String> {
        if extensions.is_empty() {
            return self.unregister();
        }
        let types = types_of(extensions);
        write(&self.icon(), crate::icon_png().ok_or("icon")?)?;
        let desktop = desktop_file(exe, &self.icon(), &types);
        write(&self.desktop(), desktop.as_bytes())?;
        self.refresh();
        // 登録から外した種類は、既定からも外す。
        let old = self.read_mimeapps()?;
        let ours = defaults(&old);
        if ours.iter().any(|t| !types.contains(&t.as_str())) {
            let keep = |t: &&str| ours.iter().any(|o| o == t);
            let kept: Vec<&str> = types.into_iter().filter(keep).collect();
            let new = match kept.is_empty() {
                true => without_us(&old),
                false => with_defaults(&old, &kept),
            };
            self.write_mimeapps(&old, &new)?;
        }
        Ok(())
    }

    fn unregister(&self) -> Result<(), String> {
        let old = self.read_mimeapps()?;
        self.write_mimeapps(&old, &without_us(&old))?;
        for path in [self.desktop(), self.icon()] {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("{}: {e}", path.display()));
                }
                _ => {}
            }
        }
        self.refresh();
        Ok(())
    }

    fn set_default(&self) -> Result<(), String> {
        let desktop = std::fs::read_to_string(self.desktop()).map_err(|e| e.to_string())?;
        let types = value_of(&desktop, "MimeType").unwrap_or_default();
        let types: Vec<&str> = types.split(';').filter(|t| !t.is_empty()).collect();
        let old = self.read_mimeapps()?;
        self.write_mimeapps(&old, &with_defaults(&old, &types))
    }

    /// 種類からアプリを引く表を作り直す。このコマンドが無い環境では、次にログインしたときなどに
    /// 反映される。
    fn refresh(&self) {
        use std::process::{Command, Stdio};
        let _ = Command::new("update-desktop-database")
            .arg(self.data.join("applications"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// 途中まで書いたものが残らないよう、別の名前で書いてから置き換える。
fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    let error = |e: std::io::Error| format!("{}: {e}", path.display());
    let dir = path.parent().unwrap_or(Path::new(""));
    std::fs::create_dir_all(dir).map_err(error)?;
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&temp, data)
        .and_then(|()| std::fs::rename(&temp, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            error(e)
        })
}

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

pub fn status() -> Status {
    match (Places::of_user(), exe()) {
        (Ok(places), Ok(exe)) => places.status(&exe),
        _ => Status {
            registered: vec![false; EXTENSIONS.len()],
            other_exe: false,
        },
    }
}

/// 渡した拡張子だけが登録してある状態にする。空なら、登録をすべて消す。
pub fn register(extensions: &[&str]) -> Result<(), String> {
    Places::of_user()?.register(&exe()?, extensions)
}

/// 登録した種類の、既定のアプリにする。
pub fn set_default() -> Result<(), String> {
    Places::of_user()?.set_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_extension_has_a_type() {
        assert!(EXTENSIONS.iter().all(|e| !mime_types(e).is_empty()));
        assert_eq!(types_of(&["jpg", "jpeg", "png"]).len(), 2);
    }

    #[test]
    fn exec_is_quoted() {
        assert_eq!(exec_line(Path::new("/a b/50%/x")), r#""/a b/50%%/x" %f"#);
        assert_eq!(exec_line(Path::new(r"/$a\b")), r#""/\\$a\\\\b" %f"#);
    }

    #[test]
    fn other_apps_stay_in_the_list() {
        let old = "# note\n[Added Associations]\nimage/png=gimp.desktop;\n\n\
                   [Default Applications]\nimage/png=eog.desktop\ntext/plain=x.desktop\n\n[Other]\n";
        let new = with_defaults(old, &["image/png", "image/gif"]);
        assert_eq!(
            new,
            "# note\n[Added Associations]\nimage/png=gimp.desktop;\n\n\
             [Default Applications]\nimage/png=sabinekoview.desktop;eog.desktop\n\
             text/plain=x.desktop\nimage/gif=sabinekoview.desktop;\n\n[Other]\n"
        );
        assert_eq!(defaults(&new), ["image/png", "image/gif"]);
        let again = with_defaults(&new, &["image/png", "image/gif"]);
        assert_eq!(again.replace("eog.desktop;", "eog.desktop"), new);
        let back = without_us(&new);
        assert_eq!(back.replace("eog.desktop;", "eog.desktop"), old);
        let from_nothing = with_defaults("", &["image/png"]);
        assert_eq!(defaults(&from_nothing), ["image/png"]);
    }

    #[test]
    fn register_and_unregister() {
        let dir = tempfile::tempdir().unwrap();
        let places = Places {
            data: dir.path().join("data"),
            config: dir.path().join("config"),
        };
        let exe = Path::new("/apps/sabinekoview");
        let count = |s: &Status| s.registered.iter().filter(|r| **r).count();
        assert_eq!(
            places.status(exe),
            Status {
                registered: vec![false; EXTENSIONS.len()],
                other_exe: false,
            }
        );

        places.register(exe, &["png", "gif", "cbz"]).unwrap();
        let status = places.status(exe);
        assert_eq!((count(&status), status.other_exe), (3, false));
        assert!(places.status(Path::new("/moved")).other_exe);
        // 登録しただけでは、既定のアプリは変わらない。
        assert!(!places.mimeapps().exists());

        places.set_default().unwrap();
        assert_eq!(defaults(&places.read_mimeapps().unwrap()).len(), 4);
        // 選び直すと、外したものは既定からも外れる。
        places.register(exe, &["png"]).unwrap();
        assert_eq!(count(&places.status(exe)), 1);
        assert_eq!(defaults(&places.read_mimeapps().unwrap()), ["image/png"]);

        places.register(exe, &[]).unwrap();
        assert!(!places.status(exe).any() && !places.icon().exists());
        assert!(defaults(&places.read_mimeapps().unwrap()).is_empty());
        places.register(exe, &[]).unwrap();
    }
}
