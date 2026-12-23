//! 撮影の情報（Exif・XMP）とコメントを、元のファイルから取り出し、保存するファイルに引き継ぐ形にする。
//!
//! 画素を変えたあとで食い違うもの（向き、画素数）は直し、変える前の姿が残る見本（サムネイル）は消す。

use std::ops::Range;

/// 引き継ぐもの。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Metadata {
    /// Exif（TIFF の形。`Exif\0\0` は付かない）。
    pub exif: Option<Vec<u8>>,
    pub xmp: Option<Vec<u8>>,
    /// JPEG・GIF・PNG のコメント。
    pub comments: Vec<Vec<u8>>,
    /// PNG の、コメントのほかの文字のチャンク（種類と中身）。PNG に保存するときだけ使う。
    pub png_text: Vec<([u8; 4], Vec<u8>)>,
}

pub const EXIF_HEADER: &[u8] = b"Exif\0\0";
pub const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
/// PNG の iTXt に XMP を入れるときの、前の部分（名前、圧縮なし、言語なし）。
pub const PNG_XMP_HEADER: &[u8] = b"XML:com.adobe.xmp\0\0\0\0\0";
pub const PNG_COMMENT: &[u8] = b"Comment\0";
/// 決まった文字のほかも入れられる、iTXt のコメント（圧縮なし、言語なし）。
pub const PNG_UTF8_COMMENT: &[u8] = b"Comment\0\0\0\0\0";
/// 1つの文字のチャンクの上限。これより大きいものは、文字ではないとみなして引き継がない。
const MAX_TEXT: usize = 1 << 20;

impl Metadata {
    /// ファイルの中身から取り出す。知らない形式や、壊れているところは飛ばす。
    pub fn read(bytes: &[u8]) -> Self {
        let mut found = Self::default();
        let _ = if bytes.starts_with(&[0xff, 0xd8]) {
            found.read_jpeg(bytes)
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            found.read_png(bytes)
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            found.read_webp(bytes)
        } else if bytes.starts_with(b"GIF8") {
            found.read_gif(bytes)
        } else {
            None
        };
        found
    }

    fn read_jpeg(&mut self, bytes: &[u8]) -> Option<()> {
        let mut at = 2;
        loop {
            let [mark, kind] = *bytes.get(at..at + 2)?.first_chunk()?;
            if mark != 0xff {
                return None;
            }
            match kind {
                0xff => {
                    at += 1; // 詰め物
                    continue;
                }
                0x01 | 0xd0..=0xd7 => {
                    at += 2;
                    continue;
                }
                0xda | 0xd9 => return None,
                _ => {}
            }
            let len = u16::from_be_bytes(*bytes.get(at + 2..)?.first_chunk()?) as usize;
            let data = bytes.get(at + 4..at + 2 + len)?;
            match kind {
                0xe1 if data.starts_with(EXIF_HEADER) && self.exif.is_none() => {
                    self.exif = Some(data[EXIF_HEADER.len()..].to_vec());
                }
                0xe1 if data.starts_with(XMP_HEADER) && self.xmp.is_none() => {
                    self.xmp = Some(data[XMP_HEADER.len()..].to_vec());
                }
                0xfe => self.comments.push(data.to_vec()),
                _ => {}
            }
            at += 2 + len;
        }
    }

    fn read_png(&mut self, bytes: &[u8]) -> Option<()> {
        let mut at = 8;
        loop {
            let len = u32::from_be_bytes(*bytes.get(at..)?.first_chunk()?) as usize;
            let kind: [u8; 4] = *bytes.get(at + 4..)?.first_chunk()?;
            let data = bytes.get(at + 8..(at + 8).checked_add(len)?)?;
            match &kind {
                b"eXIf" => self.exif = Some(data.to_vec()),
                b"iTXt" if data.starts_with(b"XML:com.adobe.xmp\0") => {
                    self.xmp = data.strip_prefix(PNG_XMP_HEADER).map(<[u8]>::to_vec);
                }
                b"tEXt" if data.starts_with(PNG_COMMENT) => {
                    self.comments.push(data[PNG_COMMENT.len()..].to_vec());
                }
                b"iTXt" if data.starts_with(PNG_UTF8_COMMENT) => {
                    self.comments.push(data[PNG_UTF8_COMMENT.len()..].to_vec());
                }
                // ほかのアプリが Exif などを文字にして入れたものは、直せないので引き継がない。
                b"tEXt" | b"zTXt" | b"iTXt"
                    if len <= MAX_TEXT && !data.starts_with(b"Raw profile type") =>
                {
                    self.png_text.push((kind, data.to_vec()));
                }
                b"IEND" => return None,
                _ => {}
            }
            at += 12 + len;
        }
    }

    fn read_webp(&mut self, bytes: &[u8]) -> Option<()> {
        let mut at = 12;
        loop {
            let len = u32::from_le_bytes(*bytes.get(at + 4..)?.first_chunk()?) as usize;
            let data = bytes.get(at + 8..(at + 8).checked_add(len)?)?;
            match &bytes[at..at + 4] {
                b"EXIF" => {
                    let exif = data.strip_prefix(EXIF_HEADER).unwrap_or(data);
                    self.exif = Some(exif.to_vec());
                }
                b"XMP " => self.xmp = Some(data.to_vec()),
                _ => {}
            }
            at += 8 + len + len % 2;
        }
    }

    fn read_gif(&mut self, bytes: &[u8]) -> Option<()> {
        // 色の表の大きさ。
        let table = |flags: u8| match flags & 0x80 {
            0 => 0,
            _ => 3 << ((flags & 7) + 1),
        };
        // 小さなかたまりの続き。読み終えた次の場所も返す。
        let blocks = |mut at: usize| {
            let mut data = Vec::new();
            loop {
                let len = usize::from(*bytes.get(at)?);
                at += 1;
                if len == 0 {
                    return Some((data, at));
                }
                data.extend_from_slice(bytes.get(at..at + len)?);
                at += len;
            }
        };
        let mut at = 13 + table(*bytes.get(10)?);
        loop {
            match *bytes.get(at)? {
                0x21 => {
                    let kind = *bytes.get(at + 1)?;
                    let (data, next) = blocks(at + 2)?;
                    if kind == 0xfe && data.len() <= MAX_TEXT {
                        self.comments.push(data);
                    }
                    at = next;
                }
                0x2c => at = blocks(at + 11 + table(*bytes.get(at + 9)?))?.1,
                _ => return None,
            }
        }
    }

    /// 保存する画像に合わせて直したもの。直せない壊れた Exif は、引き継がない。
    pub fn adapted(&self, width: u32, height: u32, dpi: Option<(f32, f32)>) -> Self {
        let mut out = self.clone();
        if let Some(exif) = out.exif.take() {
            out.exif = adapt_exif(exif, width, height, dpi);
        }
        // 見本の画像が入っている XMP は、変える前の姿が残るので引き継がない。
        out.xmp = out.xmp.filter(|x| !contains(x, b"xmpGImg:image"));
        if let Some(xmp) = &mut out.xmp {
            reset_xmp_orientation(xmp);
        }
        out
    }
}

fn contains(text: &[u8], word: &[u8]) -> bool {
    text.windows(word.len()).any(|w| w == word)
}

/// XMP の向きを「そのまま」にする。
fn reset_xmp_orientation(xmp: &mut [u8]) {
    for word in [
        &b"tiff:Orientation=\""[..],
        b"tiff:Orientation='",
        b"<tiff:Orientation>",
    ] {
        let found = xmp.windows(word.len()).position(|w| w == word);
        if let Some(digit) = found.and_then(|at| xmp.get_mut(at + word.len()))
            && digit.is_ascii_digit()
        {
            *digit = b'1';
        }
    }
}

/// Exif（TIFF の形）の中の数値を、その場で読み書きする。
struct Tiff {
    data: Vec<u8>,
    big: bool,
}

/// 1つの項目（12 バイト）の場所と、種類。
#[derive(Clone, Copy)]
struct Entry {
    at: usize,
    tag: u16,
    kind: u16,
}

const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;

impl Tiff {
    fn u16(&self, at: usize) -> Option<u16> {
        let b = *self.data.get(at..)?.first_chunk()?;
        Some(match self.big {
            true => u16::from_be_bytes(b),
            false => u16::from_le_bytes(b),
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b = *self.data.get(at..)?.first_chunk()?;
        Some(match self.big {
            true => u32::from_be_bytes(b),
            false => u32::from_le_bytes(b),
        })
    }

    fn put_u32(&mut self, at: usize, value: u32) -> Option<()> {
        let b = match self.big {
            true => value.to_be_bytes(),
            false => value.to_le_bytes(),
        };
        self.data.get_mut(at..at + 4)?.copy_from_slice(&b);
        Some(())
    }

    /// 項目の並びと、次の IFD の場所が書かれているところ。
    fn entries(&self, ifd: usize) -> Option<(Vec<Entry>, usize)> {
        let count = usize::from(self.u16(ifd)?);
        let end = ifd + 2 + count * 12;
        let entries = (0..count).map(|i| {
            let at = ifd + 2 + i * 12;
            Some(Entry {
                at,
                tag: self.u16(at)?,
                kind: self.u16(at + 2)?,
            })
        });
        Some((entries.collect::<Option<_>>()?, end))
    }

    fn number(&self, e: Entry) -> Option<u32> {
        match e.kind {
            SHORT => self.u16(e.at + 8).map(u32::from),
            LONG => self.u32(e.at + 8),
            _ => None,
        }
    }

    /// 数値の項目を書き換える。SHORT に入らない値なら、LONG に変える。
    fn set_number(&mut self, e: Entry, value: u32) -> Option<()> {
        let short = e.kind == SHORT && value <= 0xffff;
        let kind = if short { SHORT } else { LONG };
        let raw = match (self.big, short) {
            (true, true) => value << 16,
            _ => value,
        };
        let kind = match self.big {
            true => kind.to_be_bytes(),
            false => kind.to_le_bytes(),
        };
        self.data
            .get_mut(e.at + 2..e.at + 4)?
            .copy_from_slice(&kind);
        self.put_u32(e.at + 4, 1)?;
        self.put_u32(e.at + 8, raw)
    }

    fn set_rational(&mut self, e: Entry, value: f32) -> Option<()> {
        if e.kind != RATIONAL {
            return Some(());
        }
        let at = self.u32(e.at + 8)? as usize;
        self.put_u32(at, (value * 1000.0).round() as u32)?;
        self.put_u32(at + 4, 1000)
    }
}

/// 解像度だけの Exif。
pub fn dpi_exif((x, y): (f32, f32)) -> Vec<u8> {
    /// 項目の数、3つの項目、次の表の場所のあと。
    const VALUES: u32 = 8 + 2 + 3 * 12 + 4;
    let mut out = b"II*\0\x08\0\0\0\x03\0".to_vec();
    let entries = [
        (0x011a, RATIONAL, VALUES),
        (0x011b, RATIONAL, VALUES + 8),
        (0x0128, SHORT, 2),
    ];
    for (tag, kind, value) in entries {
        out.extend(u16::to_le_bytes(tag));
        out.extend(kind.to_le_bytes());
        out.extend(1u32.to_le_bytes());
        out.extend(value.to_le_bytes());
    }
    out.extend([0; 4]);
    for dpi in [x, y] {
        out.extend(((dpi * 1000.0).round() as u32).to_le_bytes());
        out.extend(1000u32.to_le_bytes());
    }
    out
}

fn adapt_exif(data: Vec<u8>, width: u32, height: u32, dpi: Option<(f32, f32)>) -> Option<Vec<u8>> {
    let big = match data.get(..4)? {
        b"MM\0*" => true,
        b"II*\0" => false,
        _ => return None,
    };
    let mut tiff = Tiff { data, big };
    let ifd0 = tiff.u32(4)? as usize;
    let (entries, next) = tiff.entries(ifd0)?;
    let mut details = None;
    for e in entries {
        match e.tag {
            0x0112 => tiff.set_number(e, 1)?,
            0x0100 => tiff.set_number(e, width)?,
            0x0101 => tiff.set_number(e, height)?,
            0x8769 => details = tiff.number(e),
            0x011a | 0x011b | 0x0128 => {
                if let Some((x, y)) = dpi {
                    match e.tag {
                        0x011a => tiff.set_rational(e, x)?,
                        0x011b => tiff.set_rational(e, y)?,
                        _ => tiff.set_number(e, 2)?, // インチ
                    }
                }
            }
            _ => {}
        }
    }
    if let Some((entries, _)) = details.and_then(|at| tiff.entries(at as usize)) {
        for e in entries {
            match e.tag {
                0xa002 => tiff.set_number(e, width)?,
                0xa003 => tiff.set_number(e, height)?,
                _ => {}
            }
        }
    }
    if let Some(ifd1) = tiff.u32(next).filter(|at| *at != 0) {
        remove_thumbnail(&mut tiff, ifd1 as usize);
        tiff.put_u32(next, 0)?;
    }
    Some(tiff.data)
}

/// 見本の画像を消す。最後にあれば切り取り、途中にあれば 0 で埋める。
fn remove_thumbnail(tiff: &mut Tiff, ifd1: usize) -> Option<()> {
    let (entries, _) = tiff.entries(ifd1)?;
    let find = |tags: [u16; 2]| {
        let numbers = entries.iter().filter(|e| tags.contains(&e.tag));
        numbers.filter_map(|e| tiff.number(*e)).next()
    };
    // JPEG の見本と、圧縮していない見本。
    let at = find([0x0201, 0x0111])? as usize;
    let len = find([0x0202, 0x0117])? as usize;
    let range: Range<usize> = at..at.checked_add(len)?.min(tiff.data.len());
    if at < 8 {
        return None;
    }
    if range.end == tiff.data.len() {
        tiff.data.truncate(range.start);
    } else {
        tiff.data.get_mut(range)?.fill(0);
    }
    Some(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 向き 6、大きさ、解像度、見本の入った Exif。
    pub fn sample_exif(big: bool) -> Vec<u8> {
        let w16 = |v: u16| {
            if big {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let w32 = |v: u32| {
            if big {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let mut out = if big {
            b"MM\0*".to_vec()
        } else {
            b"II*\0".to_vec()
        };
        out.extend(w32(8));
        let entry = |out: &mut Vec<u8>, tag: u16, kind: u16, value: u32| {
            out.extend(w16(tag));
            out.extend(w16(kind));
            out.extend(w32(1));
            if kind == SHORT {
                out.extend(w16(value as u16));
                out.extend(w16(0));
            } else {
                out.extend(w32(value));
            }
        };
        // IFD0 は 8 から 8+2+4*12+4=62、詳細は 62 から 92、値は 92、IFD1 は 100 から。
        out.extend(w16(4));
        entry(&mut out, 0x0112, SHORT, 6);
        entry(&mut out, 0x011a, RATIONAL, 92);
        entry(&mut out, 0x0128, SHORT, 3);
        entry(&mut out, 0x8769, LONG, 62);
        out.extend(w32(100));
        out.extend(w16(2));
        entry(&mut out, 0xa002, SHORT, 4000);
        entry(&mut out, 0xa003, SHORT, 3000);
        out.extend(w32(0));
        assert_eq!(out.len(), 92);
        out.extend(w32(28));
        out.extend(w32(1));
        out.extend(w16(2));
        entry(&mut out, 0x0201, LONG, 130);
        entry(&mut out, 0x0202, LONG, 6);
        out.extend(w32(0));
        assert_eq!(out.len(), 130);
        out.extend(b"THUMB!");
        out
    }

    #[test]
    fn exif_follows_the_new_image() {
        for big in [true, false] {
            let meta = Metadata {
                exif: Some(sample_exif(big)),
                ..Default::default()
            };
            let out = meta.adapted(70_000, 200, Some((300.0, 300.0)));
            let data = out.exif.unwrap();
            assert!(!contains(&data, b"THUMB!"));
            let exif = exif::Reader::new().read_raw(data).unwrap();
            let get = |tag| {
                let field = exif.get_field(tag, exif::In::PRIMARY).unwrap();
                match &field.value {
                    exif::Value::Rational(v) => v[0].to_f32() as u32,
                    v => v.get_uint(0).unwrap(),
                }
            };
            assert_eq!(get(exif::Tag::Orientation), 1);
            assert_eq!(get(exif::Tag::XResolution), 300);
            assert_eq!(get(exif::Tag::ResolutionUnit), 2);
            assert_eq!(get(exif::Tag::PixelXDimension), 70_000);
            assert_eq!(get(exif::Tag::PixelYDimension), 200);
            assert!(exif.fields().all(|f| f.ifd_num == exif::In::PRIMARY));
        }
    }

    #[test]
    fn broken_exif_is_dropped() {
        let whole = sample_exif(true);
        for len in 0..whole.len() {
            let meta = Metadata {
                exif: Some(whole[..len].to_vec()),
                ..Default::default()
            };
            meta.adapted(1, 1, Some((1.0, 1.0))); // 落ちなければよい。
        }
        let meta = Metadata {
            exif: Some(b"MM\0*\xff\xff\xff\xff".to_vec()),
            ..Default::default()
        };
        assert_eq!(meta.adapted(1, 1, None).exif, None);
    }

    #[test]
    fn xmp_is_adapted() {
        let adapt = |xmp: &[u8]| {
            let meta = Metadata {
                xmp: Some(xmp.to_vec()),
                ..Default::default()
            };
            meta.adapted(1, 1, None).xmp
        };
        assert_eq!(
            adapt(b"<a tiff:Orientation=\"8\"/>").unwrap(),
            b"<a tiff:Orientation=\"1\"/>"
        );
        assert_eq!(adapt(b"<xmpGImg:image>abc</xmpGImg:image>"), None);
    }
}
