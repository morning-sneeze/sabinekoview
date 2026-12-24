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
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::raw::types::Tag;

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

/// 書き換えてよいフォントの写しを作り、`edit` で書き換える。システムのフォント（`path` がある）は
/// 書き換えたところだけが複製される形で割り当てるので、大きなフォントでもメモリはほとんど増えない。
/// どちらも元のファイルは変わらない。
fn edited_copy(data: &FontData, path: Option<&Path>, edit: impl FnOnce(&mut [u8])) -> Blob {
    let mapped = path.and_then(|p| {
        let file = std::fs::File::open(p).ok()?;
        // SAFETY: `map_file` と同じ。書き込みはこのアプリの中だけのもので、ファイルには届かない。
        unsafe { memmap2::MmapOptions::new().map_copy(&file) }.ok()
    });
    match mapped {
        // 位置は `data` の中身から調べてあるので、同じ中身のときだけ使う。
        Some(mut map) if map.len() == data.bytes().len() => {
            edit(&mut map);
            Arc::new(map)
        }
        _ => {
            let mut bytes = data.bytes().to_vec();
            edit(&mut bytes);
            Arc::new(bytes)
        }
    }
}

struct Loader {
    db: Database,
    cache: HashMap<PathBuf, Blob>,
}

impl Loader {
    fn face(&mut self, family: &str) -> Option<FontData> {
        self.data(self.find(family)?)
    }

    /// フォントのファイルの場所。
    fn path(&self, family: &str) -> Option<PathBuf> {
        match self.db.face_source(self.find(family)?)?.0 {
            Source::File(path) => Some(path),
            _ => None,
        }
    }

    fn find(&self, family: &str) -> Option<fontdb::ID> {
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
        Some(id)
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
    let user_font_first = !proportional.is_empty();
    let latin = LATIN_UI.iter().find_map(|f| add(f, &mut defs, &mut report));
    proportional.extend(latin.clone());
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

    // 既定のフォントの見え方は変えないよう、利用者が別のフォントを選んだときだけ直す。
    if user_font_first && proportional.first() != latin.as_ref() {
        let path = match (&user_font.file, &user_font.family) {
            (Some(file), _) if proportional[0] == format!("user:{}", file.display()) => None,
            (_, family) => family.as_deref().and_then(|f| loader.path(f)),
        };
        let height = latin.and_then(|n| row_height(defs.font_data.get(&n)?));
        center_rows(&mut defs, &proportional, height, path.as_deref());
    }

    defs.families.insert(FontFamily::Proportional, proportional);
    defs.families.insert(FontFamily::Monospace, monospace);
    (defs, report)
}

/// 文字が行の上下の中央に来るよう、先頭のフォントの上下の寸法を直す。行の高さは `height`
/// （既定のフォントの行の高さ。文字の大きさを1とする）にそろえ、無ければフォントのものを使う。
///
/// 行の高さと文字を置く高さ（ベースライン）は、どちらも先頭のフォントの寸法で決まる。egui は行間（line gap）を
/// 行の下だけに足すので、行間を持つフォントでは文字が上に寄り、ボタンや一覧の行も高くなる。上下の寸法が
/// 文字と釣り合わないフォントも同じ。描く位置をずらす設定（`FontTweak::y_offset`）は、画素の境目に合わず
/// 文字がにじむので使わない。
fn center_rows(
    defs: &mut FontDefinitions,
    chain: &[String],
    height: Option<f32>,
    path: Option<&Path>,
) {
    let Some(center) = visual_center(defs, chain) else {
        return;
    };
    let Some(font) = chain.first().and_then(|n| defs.font_data.get_mut(n)) else {
        return;
    };
    let Some(height) = height.or_else(|| row_height(font)) else {
        return;
    };
    if let Some(data) = with_centered_metrics(font, center, height, path) {
        *font = Arc::new(data);
    }
}

/// フォントが決める行の高さ（文字の大きさを1とする）。
fn row_height(data: &FontData) -> Option<f32> {
    let m = skrifa::FontRef::from_index(data.bytes(), data.index)
        .ok()?
        .metrics(Size::new(1.0), LocationRef::default());
    let height = m.ascent - m.descent + m.leading;
    (height > 0.0).then_some(height)
}

/// ベースラインから文字の中央までの高さ（文字の大きさを1とする）。欧文と漢字の中央の平均。
/// 先頭のフォントに無い文字は、実際に描くのと同じく、後ろのフォントのものを使う。
fn visual_center(defs: &FontDefinitions, chain: &[String]) -> Option<f32> {
    let centers: Vec<f32> = ['H', '国']
        .into_iter()
        .filter_map(|c| {
            chain
                .iter()
                .find_map(|n| glyph_center(defs.font_data.get(n)?, c))
        })
        .collect();
    (!centers.is_empty()).then(|| centers.iter().sum::<f32>() / centers.len() as f32)
}

fn glyph_center(data: &FontData, c: char) -> Option<f32> {
    let font = skrifa::FontRef::from_index(data.bytes(), data.index).ok()?;
    let glyph = font.charmap().map(c).filter(|g| g.to_u32() != 0)?;
    let (size, location) = (Size::new(1.0), LocationRef::default());
    let bounds = font.glyph_metrics(size, location).bounds(glyph)?;
    (bounds.y_max > bounds.y_min).then_some((bounds.y_max + bounds.y_min) / 2.0)
}

/// 行の高さが `height` で、`center` が行の中央に来る寸法に書き換えたフォント。元のファイルは変えない。
fn with_centered_metrics(
    data: &FontData,
    center: f32,
    height: f32,
    path: Option<&Path>,
) -> Option<FontData> {
    let bytes = data.bytes();
    let font = skrifa::FontRef::from_index(bytes, data.index).ok()?;
    let units = f32::from(
        font.metrics(Size::unscaled(), LocationRef::default())
            .units_per_em,
    );
    let height = (height * units).round();
    let center = center * units;
    let ascent = (height / 2.0 + center).round().clamp(0.0, height);
    let values = [ascent, ascent - height, 0.0].map(|v| (v as i16).to_be_bytes());

    // 上端・下端・行間は、どちらの表でも2バイトずつこの順に並ぶ。どちらが使われるかはフォントによる。
    let base = bytes.as_ptr() as usize;
    let places: Vec<usize> = [(b"hhea", 4), (b"OS/2", 68)]
        .into_iter()
        .filter_map(|(tag, offset)| {
            let table = font.table_data(Tag::new(tag))?;
            let table = table.as_bytes();
            (table.len() >= offset + 6).then(|| table.as_ptr() as usize - base + offset)
        })
        .collect();

    let blob = edited_copy(data, path, |bytes| {
        for place in places {
            bytes[place..place + 6].copy_from_slice(values.as_flattened());
        }
    });
    Some(FontData {
        font: blob,
        ..data.clone()
    })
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

    /// 指定した上下の寸法を持つフォントファイルを、OS のフォントから作る。
    fn font_file(dir: &Path, [ascent, descent, gap]: [i16; 3]) -> PathBuf {
        let (defs, _) = build_font_definitions(&UserFont::default());
        let data = &defs.font_data[&defs.families[&FontFamily::Proportional][0]];
        let mut bytes = data.bytes().to_vec();
        let font = skrifa::FontRef::from_index(data.bytes(), data.index).unwrap();
        for (tag, offset) in [(b"hhea", 4), (b"OS/2", 68)] {
            let table = font.table_data(Tag::new(tag)).unwrap();
            let at = table.as_bytes().as_ptr() as usize - data.bytes().as_ptr() as usize + offset;
            let values = [ascent, descent, gap].map(i16::to_be_bytes);
            bytes[at..at + 6].copy_from_slice(values.as_flattened());
        }
        let path = dir.join(format!("{ascent}_{descent}_{gap}.ttf"));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn metrics(data: &FontData) -> skrifa::metrics::Metrics {
        skrifa::FontRef::from_index(data.bytes(), data.index)
            .unwrap()
            .metrics(Size::new(1.0), LocationRef::default())
    }

    /// 行の中央と、文字の中央との差（文字の大きさを1とする）と、行の高さ。
    fn off_center(defs: &FontDefinitions) -> (f32, f32) {
        let chain = &defs.families[&FontFamily::Proportional];
        let m = metrics(&defs.font_data[&chain[0]]);
        assert_eq!(m.leading, 0.0);
        let row = (m.ascent + m.descent) / 2.0;
        (
            row - visual_center(defs, chain).unwrap(),
            m.ascent - m.descent,
        )
    }

    #[test]
    fn text_of_the_chosen_font_is_centered_in_the_row() {
        let dir = tempfile::tempdir().unwrap();
        let (default, _) = build_font_definitions(&UserFont::default());
        let first = &default.families[&FontFamily::Proportional][0];
        let default_height = row_height(&default.font_data[first]).unwrap();
        // 行間が大きいもの、上に偏ったもの、下に偏ったもの。
        for values in [[1800, -250, 1000], [2600, -100, 0], [1500, -1200, 0]] {
            let path = font_file(dir.path(), values);
            let before = std::fs::read(&path).unwrap();
            let user = UserFont {
                file: Some(path.clone()),
                family: None,
            };
            let (defs, report) = build_font_definitions(&user);
            assert_eq!(report.user_font_error, None);
            let (off, height) = off_center(&defs);
            assert!(off.abs() < 0.002, "{values:?}: {off}");

            // 行の高さは既定のフォントと同じで、元のファイルは変わらない。
            assert!(
                (height - default_height).abs() < 0.002,
                "{height} / {default_height}"
            );
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
    }

    #[test]
    fn chosen_system_fonts_are_centered_and_the_default_is_untouched() {
        let (default, report) = build_font_definitions(&UserFont::default());
        for family in report.used_families {
            let user = UserFont {
                file: None,
                family: Some(family.clone()),
            };
            let (defs, _) = build_font_definitions(&user);
            // 既定の欧文のフォントを名前で選んだときは、既定の見え方と同じ。
            if defs.families[&FontFamily::Proportional][0]
                == default.families[&FontFamily::Proportional][0]
            {
                continue;
            }
            let (off, _) = off_center(&defs);
            assert!(off.abs() < 0.002, "{family}: {off}");
        }
        // 既定の並びでは、どのフォントもファイルのまま使う。
        let mut db = Database::new();
        db.load_system_fonts();
        let mut loader = Loader {
            db,
            cache: HashMap::new(),
        };
        for (name, data) in &default.font_data {
            if let Some(family) = name.strip_prefix("system:")
                && let Some(original) = loader.face(family)
            {
                assert!(original.bytes() == data.bytes(), "{name}");
            }
        }
    }
}
