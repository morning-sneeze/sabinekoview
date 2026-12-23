//! SVG を描く（resvg。シート No.205）。線や文字の情報のまま持ち、表示する大きさが変わるたびに
//! その大きさで描き直すので、拡大してもぼやけない。
//!
//! 安全のため、SVG が指しているほかのファイルやインターネットの画像は読まない
//! （ブラウザーが画像として SVG を出すときと同じ）。SVG の中に埋め込まれた画像は出す。

use std::sync::{Arc, LazyLock};

use fontdb::{Database, Family, ID, Query, Weight};
use image::RgbaImage;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{
    Font, FontData, FontKey, FontResolver, FontdbResolver, ImageHrefResolver, Options, Resolvers,
    Tree,
};

use crate::fonts::FALLBACK_FAMILIES;
use crate::resample::Params;

/// 原寸の上限（長い辺と、画素数）。とても大きい寸法が書いてあっても、メモリを使い切らない。
const MAX_SIDE: f64 = 8192.0;
const MAX_PIXELS: f64 = 16_000_000.0;

/// 入れ子の深さの上限。深すぎるものを描こうとすると、スタックがあふれてアプリごと落ちる。
const MAX_DEPTH: u32 = 256;

/// 読んだ SVG と、その向き。
pub struct Drawing {
    tree: Tree,
    /// 向きを変える前の、原寸（画素）。
    size: (u32, u32),
    /// 時計回りに 90° 回す回数。
    turns: u8,
}

/// 中身の先頭で、SVG（または gzip で縮めた SVG）かを見分ける。
pub fn is_svg(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return true;
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let head = &bytes[..bytes.len().min(64 << 10)];
    head.trim_ascii_start().starts_with(b"<")
        && (find(head, b"<svg") || find(head, b":svg") || find(head, b"http://www.w3.org/2000/svg"))
}

fn find(text: &[u8], word: &[u8]) -> bool {
    text.windows(word.len()).any(|w| w == word)
}

impl Drawing {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let options = Options {
            languages: languages(),
            max_depth: MAX_DEPTH,
            ..Options::default()
        };
        let resolvers = Resolvers {
            image_href: ImageHrefResolver {
                resolve_data: ImageHrefResolver::default_data_resolver(),
                resolve_string: Box::new(|_, _, _| None),
            },
            font: &*FONTS,
        };
        let tree = Tree::from_data(bytes, &options, &resolvers).map_err(|e| e.to_string())?;
        let (w, h) = (
            f64::from(tree.size().width()),
            f64::from(tree.size().height()),
        );
        let scale = (MAX_SIDE / w.max(h))
            .min((MAX_PIXELS / (w * h)).sqrt())
            .min(1.0);
        let pixels = |v: f64| ((v * scale).round() as u32).max(1);
        Ok(Self {
            size: (pixels(w), pixels(h)),
            tree,
            turns: 0,
        })
    }

    pub fn turned(mut self, turns: u8) -> Self {
        self.turns = turns % 4;
        self
    }

    /// 向きを変えたあとの原寸。
    pub fn dimensions(&self) -> (u32, u32) {
        if self.turns % 2 == 1 {
            (self.size.1, self.size.0)
        } else {
            self.size
        }
    }

    /// 原寸で描く。
    pub fn draw(&self) -> Result<RgbaImage, String> {
        let (w, h) = self.dimensions();
        self.render((w, h), (0, 0), (w, h))
            .ok_or_else(|| "cannot allocate image".into())
    }

    /// 全体を `params` の大きさにしたときの、`params.region` の範囲を描く。
    pub fn scale(&self, params: &Params) -> RgbaImage {
        let r = params.region;
        let full = (params.dst_width, params.dst_height);
        self.render(full, (r.x, r.y), (r.width, r.height))
            .unwrap_or_else(|| RgbaImage::new(r.width, r.height))
    }

    fn render(&self, full: (u32, u32), offset: (u32, u32), size: (u32, u32)) -> Option<RgbaImage> {
        let mut pixmap = Pixmap::new(size.0, size.1)?;
        let (dw, dh) = (full.0 as f32, full.1 as f32);
        // 向きを変える前の大きさに合わせて伸ばしてから、回す。
        let (ow, oh) = if self.turns % 2 == 1 {
            (dh, dw)
        } else {
            (dw, dh)
        };
        let sx = ow / self.tree.size().width();
        let sy = oh / self.tree.size().height();
        // x' = a*x + c*y + e, y' = b*x + d*y + f
        let turned = match self.turns {
            1 => Transform::from_row(0.0, sx, -sy, 0.0, dw, 0.0),
            2 => Transform::from_row(-sx, 0.0, 0.0, -sy, dw, dh),
            3 => Transform::from_row(0.0, -sx, sy, 0.0, 0.0, dh),
            _ => Transform::from_scale(sx, sy),
        };
        let transform = turned.post_translate(-(offset.0 as f32), -(offset.1 as f32));
        resvg::render(&self.tree, transform, &mut pixmap.as_mut());
        // 色に掛けてある透明度を戻す。
        let mut data = pixmap.take();
        for p in data.as_chunks_mut::<4>().0 {
            let a = u32::from(p[3]);
            if a != 0 && a != 255 {
                for v in &mut p[..3] {
                    *v = ((u32::from(*v) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        RgbaImage::from_raw(size.0, size.1, data)
    }
}

/// SVG の中で言葉ごとに絵を分けてあるとき（`systemLanguage`）に使う言葉。
fn languages() -> Vec<String> {
    let mut list = Vec::new();
    if let Some(locale) = sys_locale::get_locale() {
        list.extend(locale.split(['-', '_']).next().map(str::to_owned));
    }
    list.push("en".into());
    list
}

/// OS のフォント。文字のある SVG を初めて読むときに、一度だけ調べる。
static FONTS: LazyLock<Fonts> = LazyLock::new(|| Fonts::new(system_fonts()));

/// 代わりのフォントを、アプリの画面と同じ順（日本語を先）で選ぶ。
struct Fonts {
    db: Arc<Database>,
    /// `FontKey` の番号の順（`FontdbResolver` は、`Database::faces` の順に番号を付ける）。
    ids: Vec<ID>,
    inner: FontdbResolver,
}

fn system_fonts() -> Database {
    let mut found = Database::new();
    found.load_system_fonts();
    let rank = |name: &str| {
        FALLBACK_FAMILIES
            .iter()
            .position(|f| *f == name)
            .unwrap_or(usize::MAX)
    };
    // 代わりのフォントは並んでいる順に調べられるので、使いたい順に並べ直す。
    let mut faces: Vec<_> = found.faces().cloned().collect();
    faces.sort_by_cached_key(|f| {
        let best = f.families.iter().map(|(n, _)| rank(n)).min();
        (
            best.unwrap_or(usize::MAX),
            f.weight.0.abs_diff(Weight::NORMAL.0),
        )
    });
    let generic = [
        Family::Serif,
        Family::SansSerif,
        Family::Cursive,
        Family::Fantasy,
        Family::Monospace,
    ]
    .map(|f| found.family_name(&f).to_owned());
    let mut db = Database::new();
    let first = faces
        .iter()
        .find_map(|f| f.families.first().map(|(n, _)| n.clone()))
        .unwrap_or_default();
    let has = |name: &String| {
        faces
            .iter()
            .any(|f| f.families.iter().any(|(n, _)| n == name))
    };
    // OS に無い名前なら、文字が消えないよう、ある物に替える。
    let [serif, sans, cursive, fantasy, mono] =
        generic.map(|n| if has(&n) { n } else { first.clone() });
    db.set_serif_family(serif);
    db.set_sans_serif_family(sans);
    db.set_cursive_family(cursive);
    db.set_fantasy_family(fantasy);
    db.set_monospace_family(mono);
    for face in faces {
        db.push_face_info(face);
    }
    db
}

impl Fonts {
    fn new(db: Database) -> Self {
        let db = Arc::new(db);
        let shared = db.clone();
        Self {
            ids: db.faces().map(|f| f.id).collect(),
            db,
            inner: FontdbResolver::new(move || shared),
        }
    }

    /// 同じフォントの、頼まれた太さと傾きのもの。
    fn same_family(&self, key: FontKey, font: &Font) -> Option<FontKey> {
        let id = *self.ids.get(usize::try_from(key.0).ok()?)?;
        let (family, _) = self.db.face(id)?.families.first()?;
        let id = self.db.query(&Query {
            families: &[Family::Name(family)],
            weight: Weight(font.weight()),
            stretch: font.stretch().into(),
            style: font.style().into(),
        })?;
        let index = self.ids.iter().position(|i| *i == id)?;
        Some(FontKey(index as u64))
    }
}

impl FontResolver for Fonts {
    fn select_font(&self, font: &Font) -> Option<FontKey> {
        self.inner.select_font(font)
    }

    fn select_fallback(&self, c: char, font: &Font, used: &[FontKey]) -> Option<FontKey> {
        let key = self.inner.select_fallback(c, font, used)?;
        let better = self.same_family(key, font).filter(|k| !used.contains(k));
        Some(better.unwrap_or(key))
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        self.inner.load(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resample::{Method, Region};

    /// 左上だけ赤い 20×10。
    const CORNER: &[u8] = br##"<?xml version="1.0"?>
        <svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
        <rect width="10" height="5" fill="#f00"/></svg>"##;

    fn params(w: u32, h: u32, region: Region) -> Params {
        Params {
            dst_width: w,
            dst_height: h,
            region,
            method: Method::Simple,
            linear_light: false,
        }
    }

    #[test]
    fn recognizes_svg() {
        assert!(is_svg(CORNER));
        assert!(is_svg(b"\xef\xbb\xbf<svg/>"));
        assert!(!is_svg(b"<html><body></body></html>"));
        assert!(!is_svg(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn turns_like_pixels() {
        use image::imageops;
        let flat = Drawing::parse(CORNER).unwrap().draw().unwrap();
        let turned = |n| Drawing::parse(CORNER).unwrap().turned(n).draw().unwrap();
        assert_eq!(turned(0), flat);
        assert_eq!(turned(1), imageops::rotate90(&flat));
        assert_eq!(turned(2), imageops::rotate180(&flat));
        assert_eq!(turned(3), imageops::rotate270(&flat));
    }

    #[test]
    fn enlarging_stays_sharp() {
        let d = Drawing::parse(CORNER).unwrap();
        let all = d.scale(&params(2000, 1000, Region::full(2000, 1000)));
        // 境目の両側が、中間の色にならない。
        assert_eq!(all.get_pixel(999, 499).0, [255, 0, 0, 255]);
        assert_eq!(all.get_pixel(1000, 499).0[3], 0);
        // 一部だけ描いても、同じ絵になる。
        let region = Region {
            x: 950,
            y: 450,
            width: 100,
            height: 100,
        };
        let part = d.scale(&params(2000, 1000, region));
        let cut = image::imageops::crop_imm(&all, 950, 450, 100, 100).to_image();
        assert_eq!(part, cut);
    }

    #[test]
    fn huge_sizes_are_limited() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1000000" height="500000"/>"#;
        let (w, h) = Drawing::parse(svg).unwrap().dimensions();
        assert!(w <= 8192 && w as u64 * h as u64 <= 16_100_000, "{w}x{h}");
        assert!((w as f64 / h as f64 - 2.0).abs() < 0.01);
    }

    #[test]
    fn other_files_are_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("x.png");
        RgbaImage::from_pixel(4, 4, image::Rgba([0, 255, 0, 255]))
            .save(&png)
            .unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
            width="4" height="4"><image width="4" height="4" xlink:href="{}"/></svg>"#,
            png.display()
        );
        let image = Drawing::parse(svg.as_bytes()).unwrap().draw().unwrap();
        assert!(image.pixels().all(|p| p.0[3] == 0));
    }

    #[test]
    fn deep_nesting_does_not_crash() {
        for depth in [200, 1000, 100_000] {
            let open = r#"<g opacity="0.9">"#.repeat(depth);
            let close = "</g>".repeat(depth);
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
                {open}<rect width="4" height="4"/>{close}</svg>"#
            );
            let _ = Drawing::parse(svg.as_bytes()).map(|d| d.draw());
        }
    }
}
