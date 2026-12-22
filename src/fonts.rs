//! 画面の文字に使うフォント。フォントは同梱せず（eguiの既定フォントも使わない）、OSに入っているものを読む。
//! 欧文の基本フォントの後ろに、日本語→中国語→韓国語→その他の順で代わりのフォントをつなぐ。
//!
//! すべてを読むと時間がかかる（Windows の初回の起動で数秒）ので、2段に分ける。最初の描画には欧文と日本語の
//! 1つだけを使い（`quick_font_definitions`）、残りは裏で読んで後から足す（`build_font_definitions`）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::epaint::text::Blob;
use egui::{FontData, FontDefinitions, FontFamily};
use fontdb::{Database, Family, Query, Source};

/// 欧文の基本フォント（最初に見つかった1つを使う）。
const LATIN_UI: &[&str] = &[
    "Segoe UI",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Cantarell",
    "Ubuntu",
];

/// 等幅の基本フォント（最初に見つかった1つを使う）。
const LATIN_MONO: &[&str] = &[
    "Cascadia Mono",
    "Consolas",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
];

/// `FALLBACK_FAMILIES` の先頭から数えた、日本語のフォントの数。
const JAPANESE_FAMILIES: usize = 11;

/// 最初の描画に使うフォントのファイル（Windows の Fonts フォルダーの中の名前）。
/// フォルダー全体を調べずに済むよう、決まった名前のものだけを開く。
#[cfg(windows)]
const QUICK_FILES: &[&str] = &[
    "segoeui.ttf",
    "CascadiaMono.ttf",
    "consola.ttf",
    "YuGothM.ttc",
    "YuGothR.ttc",
    "meiryo.ttc",
    "msgothic.ttc",
];

/// 代わりのフォント（見つかったものをすべて、この順でつなぐ）。WindowsとLinuxの代表的なものを並べる。
pub const FALLBACK_FAMILIES: &[&str] = &[
    // 日本語
    "Yu Gothic UI",
    "Meiryo UI",
    "Meiryo",
    "MS UI Gothic",
    "Noto Sans CJK JP",
    "Noto Sans JP",
    "Source Han Sans JP",
    "IPAexGothic",
    "IPAGothic",
    "VL Gothic",
    "TakaoPGothic",
    // 中国語（簡体・繁体）
    "Microsoft YaHei UI",
    "Microsoft JhengHei UI",
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "WenQuanYi Micro Hei",
    // 韓国語
    "Malgun Gothic",
    "Noto Sans CJK KR",
    "NanumGothic",
    // その他の文字と記号
    "Nirmala UI",
    "Leelawadee UI",
    "Ebrima",
    "Segoe UI Symbol",
    "Noto Sans Arabic",
    "Noto Sans Hebrew",
    "Noto Sans Thai",
    "Noto Sans Devanagari",
    "Noto Sans Symbols",
    "Noto Sans Symbols 2",
    "DejaVu Sans",
];

/// 利用者が選んだフォント。ファイルがあればそれを、無ければ OS のフォントの名前で選ぶ。
/// どちらも、決まった順の代わりのフォントの前に置く。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserFont {
    pub file: Option<PathBuf>,
    pub family: Option<String>,
}

/// OS に入っているフォントの名前（重ならないよう並べたもの）。設定の画面で選ぶのに使う。
pub fn system_families() -> Vec<String> {
    let mut db = Database::new();
    db.load_system_fonts();
    let mut names: Vec<String> = db
        .faces()
        .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// フォントの組み立ての結果。
#[derive(Debug, Default)]
pub struct FontReport {
    pub used_families: Vec<String>,
    pub user_font_error: Option<String>,
}

/// フォントのファイルをメモリに割り当てる。中身は使ったところだけが読まれ、OS が共有するので、
/// 日本語・中国語・韓国語の大きなフォントを並べても、アプリのメモリはほとんど増えない。
fn map_file(path: &Path) -> Option<Blob> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: OS に入っているフォントのファイルだけに使う。読むだけで書き換えない。
    // 使っている間にほかのアプリが中身を書き換えないことが前提（OS のフォントは入れ替えで更新される）。
    match unsafe { memmap2::Mmap::map(&file) } {
        Ok(map) => Some(Arc::new(map)),
        Err(_) => Some(Arc::new(std::fs::read(path).ok()?)),
    }
}

struct Loader {
    db: Database,
    cache: HashMap<PathBuf, Blob>,
}

impl Loader {
    fn face(&mut self, family: &str) -> Option<FontData> {
        let query = Query {
            families: &[Family::Name(family)],
            ..Query::default()
        };
        let id = self.db.query(&query)?;
        // 名前が違っても近いものを返すことがあるので、名前が合うかを確かめる。
        let info = self.db.face(id)?;
        if !info
            .families
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(family))
        {
            return None;
        }
        self.data(id)
    }

    fn any_face(&mut self) -> Option<FontData> {
        let id = self.db.faces().next()?.id;
        self.data(id)
    }

    fn data(&mut self, id: fontdb::ID) -> Option<FontData> {
        let (source, index) = self.db.face_source(id)?;
        let blob: Blob = match source {
            Source::Binary(data) => data,
            Source::SharedFile(_, data) => data,
            Source::File(path) => match self.cache.get(&path) {
                Some(b) => b.clone(),
                None => {
                    let b = map_file(&path)?;
                    self.cache.insert(path, b.clone());
                    b
                }
            },
        };
        Some(FontData::from_blob(blob, index))
    }
}

/// 設定で指定されたフォントファイル（あれば）を先頭に、OSのフォントを後ろにつないだ定義を作る。
pub fn build_font_definitions(user_font: &UserFont) -> (FontDefinitions, FontReport) {
    let mut db = Database::new();
    db.load_system_fonts();
    definitions(db, user_font, false)
}

/// 最初の描画のための定義。欧文と、日本語のフォント1つだけを読む。
/// 見た目が変わらないよう、選ぶ順番は `build_font_definitions` と同じ。
pub fn quick_font_definitions(user_font: &UserFont) -> (FontDefinitions, FontReport) {
    // 名前で選んだフォントは、決まったファイルの中に無いことがあるので、全部を調べる。
    if user_font.family.is_some() {
        return build_font_definitions(user_font);
    }
    let mut db = Database::new();
    load_quick_fonts(&mut db);
    let quick = definitions(db, user_font, true);
    // 決まった名前のフォントが1つも無ければ、全部を調べる。
    if quick.0.font_data.is_empty() {
        return build_font_definitions(user_font);
    }
    quick
}

#[cfg(windows)]
fn load_quick_fonts(db: &mut Database) {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let dir = std::path::Path::new(&root).join("Fonts");
    for name in QUICK_FILES {
        let _ = db.load_font_file(dir.join(name));
    }
}

/// Windows 以外では、フォントの場所が決まっていないので全部を調べる（見出しだけを読むので速い）。
#[cfg(not(windows))]
fn load_quick_fonts(db: &mut Database) {
    db.load_system_fonts();
}

fn definitions(db: Database, user_font: &UserFont, quick: bool) -> (FontDefinitions, FontReport) {
    let mut defs = FontDefinitions::empty();
    let mut report = FontReport::default();
    let mut proportional: Vec<String> = Vec::new();
    let mut monospace: Vec<String> = Vec::new();

    if let Some(path) = &user_font.file {
        match std::fs::read(path) {
            Ok(bytes) => {
                let name = format!("user:{}", path.display());
                defs.font_data
                    .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
                proportional.push(name.clone());
                monospace.push(name);
            }
            Err(e) => report.user_font_error = Some(format!("{}: {e}", path.display())),
        }
    }

    let mut loader = Loader {
        db,
        cache: HashMap::new(),
    };
    let mut add = |family: &str, defs: &mut FontDefinitions, report: &mut FontReport| {
        let name = format!("system:{family}");
        if defs.font_data.contains_key(&name) {
            return Some(name);
        }
        let data = loader.face(family)?;
        defs.font_data.insert(name.clone(), Arc::new(data));
        report.used_families.push(family.to_owned());
        Some(name)
    };

    if let Some(family) = &user_font.family {
        match add(family, &mut defs, &mut report) {
            Some(n) => {
                proportional.push(n.clone());
                monospace.push(n);
            }
            None => report.user_font_error = Some(format!("{family}: not found")),
        }
    }
    if let Some(n) = LATIN_UI.iter().find_map(|f| add(f, &mut defs, &mut report)) {
        proportional.push(n);
    }
    if let Some(n) = LATIN_MONO
        .iter()
        .find_map(|f| add(f, &mut defs, &mut report))
    {
        monospace.push(n);
    }
    let fallbacks: Vec<String> = if quick {
        FALLBACK_FAMILIES[..JAPANESE_FAMILIES]
            .iter()
            .find_map(|f| add(f, &mut defs, &mut report))
            .into_iter()
            .collect()
    } else {
        FALLBACK_FAMILIES
            .iter()
            .filter_map(|f| add(f, &mut defs, &mut report))
            .collect()
    };
    for n in fallbacks {
        if !proportional.contains(&n) {
            proportional.push(n.clone());
        }
        if !monospace.contains(&n) {
            monospace.push(n);
        }
    }

    // 候補が1つも無い環境では、OSにあるどれか1つを使う。
    if proportional.is_empty()
        && let Some(data) = loader.any_face()
    {
        let name = "system:any".to_owned();
        defs.font_data.insert(name.clone(), Arc::new(data));
        proportional.push(name.clone());
        monospace.push(name);
    }

    defs.families.insert(FontFamily::Proportional, proportional);
    defs.families.insert(FontFamily::Monospace, monospace);
    (defs, report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_fonts_are_a_prefix_of_all_fonts() {
        assert_eq!(FALLBACK_FAMILIES[JAPANESE_FAMILIES - 1], "TakaoPGothic");
        let (quick, _) = quick_font_definitions(&UserFont::default());
        let (all, _) = build_font_definitions(&UserFont::default());
        // 後から足しても、最初に使ったフォントの順番は変わらない（文字の見た目が変わらない）。
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            assert!(
                all.families[&family].starts_with(&quick.families[&family]),
                "{family:?}: {:?} / {:?}",
                quick.families[&family],
                all.families[&family]
            );
        }
    }
}
