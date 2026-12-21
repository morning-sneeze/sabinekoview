//! 画面の文字に使うフォント。フォントは同梱せず（eguiの既定フォントも使わない）、OSに入っているものを読む。
//! 欧文の基本フォントの後ろに、日本語→中国語→韓国語→その他の順で代わりのフォントをつなぐ。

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

/// フォントの組み立ての結果。
#[derive(Debug, Default)]
pub struct FontReport {
    pub used_families: Vec<String>,
    pub user_font_error: Option<String>,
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
                    let b: Blob = Arc::new(std::fs::read(&path).ok()?);
                    self.cache.insert(path, b.clone());
                    b
                }
            },
        };
        Some(FontData::from_blob(blob, index))
    }
}

/// 設定で指定されたフォントファイル（あれば）を先頭に、OSのフォントを後ろにつないだ定義を作る。
pub fn build_font_definitions(user_font: Option<&Path>) -> (FontDefinitions, FontReport) {
    let mut defs = FontDefinitions::empty();
    let mut report = FontReport::default();
    let mut proportional: Vec<String> = Vec::new();
    let mut monospace: Vec<String> = Vec::new();

    if let Some(path) = user_font {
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

    let mut db = Database::new();
    db.load_system_fonts();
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

    if let Some(n) = LATIN_UI.iter().find_map(|f| add(f, &mut defs, &mut report)) {
        proportional.push(n);
    }
    if let Some(n) = LATIN_MONO
        .iter()
        .find_map(|f| add(f, &mut defs, &mut report))
    {
        monospace.push(n);
    }
    let fallbacks: Vec<String> = FALLBACK_FAMILIES
        .iter()
        .filter_map(|f| add(f, &mut defs, &mut report))
        .collect();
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
