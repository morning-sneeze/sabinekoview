//! 画像を、形式ごとの設定でファイルに保存する（シート No.41・No.104〜No.108）。
//!
//! 保存は、メモリの中で最後まで作ってから、同じフォルダーの別の名前に書き、書き終えたものを
//! 元のファイルと置き換える。途中で失敗しても、元のファイルはそのまま残る。

use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use image::RgbaImage;
use moxcms::ColorProfile;
use serde::{Deserialize, Serialize};

mod encode;
pub mod metadata;

use crate::app_info;
use crate::color;
use metadata::Metadata;

/// 保存できる形式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Bmp,
    Gif,
    Jpeg,
    Png,
    Webp,
}

impl Format {
    pub const ALL: [Format; 5] = [
        Format::Bmp,
        Format::Gif,
        Format::Jpeg,
        Format::Png,
        Format::Webp,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Format::Bmp => "BMP",
            Format::Gif => "GIF",
            Format::Jpeg => "JPEG",
            Format::Png => "PNG",
            Format::Webp => "WebP",
        }
    }

    /// 拡張子。最初のものを、名前に付ける。
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Format::Bmp => &["bmp", "dib"],
            Format::Gif => &["gif"],
            Format::Jpeg => &["jpg", "jpeg", "jpe", "jfif"],
            Format::Png => &["png"],
            Format::Webp => &["webp"],
        }
    }

    /// 名前の拡張子から決める。
    pub fn of(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        let known = |f: &Self| f.extensions().contains(&ext.as_str());
        Self::ALL.into_iter().find(known)
    }

    /// 縦と横の上限（画素）。
    fn max_side(self) -> u32 {
        match self {
            Format::Gif | Format::Jpeg => 65_535,
            Format::Webp => 16_384,
            Format::Bmp | Format::Png => i32::MAX as u32,
        }
    }

    /// 透明な部分を残せるか。
    pub fn has_alpha(self) -> bool {
        matches!(self, Format::Gif | Format::Png | Format::Webp)
    }
}

/// 透明な部分の扱い。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transparency {
    /// 画像の透明な部分をそのまま残す。
    #[default]
    Keep,
    /// 透明にせず、決めた色で塗る。
    Fill,
    /// 決めた色の部分も透明にする。
    Color,
}

impl Transparency {
    pub const ALL: [(Transparency, &'static str); 3] = [
        (Transparency::Keep, "save-alpha-keep"),
        (Transparency::Fill, "save-alpha-fill"),
        (Transparency::Color, "save-alpha-color"),
    ];
}

/// PNG の、行ごとの下ごしらえ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PngFilter {
    /// 行ごとに、よく縮みそうなものを選ぶ。
    #[default]
    Auto,
    None,
    Sub,
    Up,
    Average,
    Paeth,
}

impl PngFilter {
    pub const ALL: [PngFilter; 6] = [
        PngFilter::Auto,
        PngFilter::None,
        PngFilter::Sub,
        PngFilter::Up,
        PngFilter::Average,
        PngFilter::Paeth,
    ];
}

/// 保存の設定。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveSettings {
    /// 「名前を付けて保存」で、前に選んだ形式。
    pub format: Option<Format>,
    pub transparency: Transparency,
    /// 透明にする色。
    pub transparent_color: [u8; 3],
    /// 透明を残せないときに、透明な部分を塗る色。
    pub fill_color: [u8; 3],
    pub bmp_top_down: bool,
    /// GIF で色を減らすとき、点を散らして色の段差を目立たなくする。
    pub gif_dither: bool,
    pub jpeg_quality: u8,
    pub jpeg_progressive: bool,
    /// 色の細かさを半分にする（4:2:0）。
    pub jpeg_subsampling: bool,
    pub png_level: u8,
    pub png_filter: PngFilter,
    /// 撮影の情報とコメントを引き継ぐ。
    pub keep_metadata: bool,
    /// 元のファイルの更新日時を引き継ぐ。
    pub keep_time: bool,
    /// 「上書き保存」の前に確かめる。
    pub confirm_overwrite: bool,
    /// 「上書き保存」でも、保存の設定の画面を出す。
    pub overwrite_dialog: bool,
    /// 変更を保存しないで離れる前に確かめる。
    pub confirm_unsaved: bool,
    /// 90° の回転と反転だけなら、確かめない。
    pub ignore_turns: bool,
    /// 「名前を付けて保存」で、前に選んだフォルダーから始める。
    pub keep_folder: bool,
    pub folder: Option<PathBuf>,
}

impl Default for SaveSettings {
    fn default() -> Self {
        Self {
            format: None,
            transparency: Transparency::Keep,
            transparent_color: [255; 3],
            fill_color: [255; 3],
            bmp_top_down: false,
            gif_dither: true,
            jpeg_quality: 92,
            jpeg_progressive: false,
            jpeg_subsampling: false,
            png_level: 6,
            png_filter: PngFilter::Auto,
            keep_metadata: true,
            keep_time: false,
            confirm_overwrite: true,
            overwrite_dialog: false,
            confirm_unsaved: true,
            ignore_turns: false,
            keep_folder: false,
            folder: None,
        }
    }
}

/// 画像に埋め込まれていた、sRGB でない色の情報。
#[derive(Clone)]
pub struct Profile {
    pub icc: Vec<u8>,
    pub color: ColorProfile,
}

/// 保存する中身。
pub struct Content<'a> {
    pub image: &'a RgbaImage,
    /// 画素が sRGB でないときの、色の情報。
    pub profile: Option<&'a Profile>,
    pub dpi: Option<(f32, f32)>,
    pub metadata: Option<&'a Metadata>,
}

/// 保存できなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// この形式では、縦か横が大きすぎる（上限の画素数）。
    TooLarge(Format, u32),
    /// 書き込み禁止のファイル。
    ReadOnly,
    Other(String),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        Failure::Other(e.to_string())
    }
}

/// ファイルの中身を作る。
pub fn encode(content: &Content, format: Format, s: &SaveSettings) -> Result<Vec<u8>, Failure> {
    let (width, height) = content.image.dimensions();
    if width.max(height) > format.max_side() {
        return Err(Failure::TooLarge(format, format.max_side()));
    }
    let mut image = Cow::Borrowed(content.image);
    // 色の情報を入れられない形式では、色が変わって見えないように、画素を sRGB に直す。
    let mut icc = None;
    if let Some(p) = content.profile {
        if matches!(format, Format::Bmp | Format::Gif) {
            color::rgba_to_srgb(image.to_mut(), &p.color);
        } else {
            icc = Some(p.icc.as_slice());
        }
    }
    let transparency = match format.has_alpha() {
        true => s.transparency,
        false => Transparency::Fill,
    };
    let opaque = image.pixels().all(|p| p[3] == 255);
    match transparency {
        Transparency::Fill if !opaque => fill_transparent(image.to_mut(), s.fill_color),
        Transparency::Color => {
            let [r, g, b] = s.transparent_color;
            let found = |p: &image::Rgba<u8>| p.0 == [r, g, b, 255];
            if image.pixels().any(found) {
                let pixels = image.to_mut().pixels_mut();
                pixels.filter(|p| found(p)).for_each(|p| p[3] = 0);
            }
        }
        _ => {}
    }
    let mut metadata = content
        .metadata
        .map(|m| m.adapted(width, height, content.dpi))
        .unwrap_or_default();
    // WebP には解像度を書く所が無いので、Exif に入れる。
    if let (Format::Webp, None, Some(dpi)) = (format, &metadata.exif, content.dpi) {
        metadata.exif = Some(metadata::dpi_exif(dpi));
    }
    let extra = encode::Extra {
        icc,
        dpi: content.dpi,
        metadata,
    };
    let result = match format {
        Format::Bmp => Ok(encode::bmp(&image, &extra, s)),
        Format::Gif => encode::gif(&image, &extra, s),
        Format::Jpeg => encode::jpeg(&image, extra, s),
        Format::Png => encode::png(&image, &extra, s),
        Format::Webp => encode::webp(&image, extra),
    };
    result.map_err(Failure::Other)
}

/// 透明な部分を、色で塗る。
pub fn fill_transparent(image: &mut RgbaImage, color: [u8; 3]) {
    for p in image.pixels_mut().filter(|p| p[3] != 255) {
        let a = u32::from(p[3]);
        for (c, back) in p.0.iter_mut().zip(color) {
            *c = ((u32::from(*c) * a + u32::from(back) * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
}

/// `path` に書く。すでにあるファイルは、すべて書き終えてから置き換える。
/// `time` があれば、更新日時をそれにする。
pub fn write(path: &Path, data: &[u8], time: Option<SystemTime>) -> Result<(), Failure> {
    // リンクなら、リンクを壊さないよう、その先のファイルを置き換える。
    let is_link = path.symlink_metadata().is_ok_and(|m| m.is_symlink());
    let target = match is_link {
        true => path.canonicalize()?,
        false => path.to_path_buf(),
    };
    let old = std::fs::metadata(&target).ok();
    if old.as_ref().is_some_and(|m| m.permissions().readonly()) {
        return Err(Failure::ReadOnly);
    }
    let name = format!(".{}-{}.part", app_info::APP_ID, std::process::id());
    let part = target.with_file_name(name);
    let result = write_part(&part, data, time)
        .and_then(|()| replace(&part, &target, old.map(|m| m.permissions())));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    Ok(result?)
}

fn write_part(part: &Path, data: &[u8], time: Option<SystemTime>) -> io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create(part)?;
    file.write_all(data)?;
    if let Some(time) = time {
        // 日時を変えられない場所でも、保存は成功とする。
        let _ = file.set_modified(time);
    }
    // 電源が切れても、置き換えたあとの中身が空にならないようにする。
    file.sync_all()
}

#[cfg(not(windows))]
fn replace(part: &Path, target: &Path, old: Option<std::fs::Permissions>) -> io::Result<()> {
    if let Some(permissions) = old {
        let _ = std::fs::set_permissions(part, permissions);
    }
    std::fs::rename(part, target)
}

/// 元のファイルの属性やアクセス権を残して置き換える。
#[cfg(windows)]
fn replace(part: &Path, target: &Path, old: Option<std::fs::Permissions>) -> io::Result<()> {
    use windows::Win32::Storage::FileSystem::{REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW};
    use windows::core::HSTRING;
    if old.is_some() {
        let (to, from) = (HSTRING::from(target), HSTRING::from(part));
        let flags = REPLACEFILE_IGNORE_MERGE_ERRORS;
        // SAFETY: どちらも、呼び出しの間生きている、終わりの付いた文字列。
        let done = unsafe { ReplaceFileW(&to, &from, None, flags, None, None) };
        if done.is_ok() {
            return Ok(());
        }
        // 使えない場所（ネットワークなど）では、下の方法で置き換える。
    }
    std::fs::rename(part, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode;
    use image::Rgba;
    use std::sync::Arc;

    /// 色の多い画像。`alpha` なら、透明と半透明の部分も入れる。
    fn sample(alpha: bool) -> RgbaImage {
        RgbaImage::from_fn(61, 47, |x, y| {
            let a = match (alpha, x % 5) {
                (true, 0) => 0,
                (true, 1) => 128,
                _ => 255,
            };
            Rgba([(x * 4) as u8, (y * 5) as u8, (x * y) as u8, a])
        })
    }

    fn save(image: &RgbaImage, format: Format, s: &SaveSettings) -> Vec<u8> {
        let content = Content {
            image,
            profile: None,
            dpi: Some((300.0, 150.0)),
            metadata: None,
        };
        encode(&content, format, s).unwrap()
    }

    fn load(bytes: Vec<u8>) -> decode::Decoded {
        decode::decode_bytes(Arc::new(bytes), false).unwrap()
    }

    #[test]
    fn lossless_formats_keep_every_pixel() {
        let mut settings = vec![SaveSettings::default()];
        settings.extend(PngFilter::ALL.map(|png_filter| SaveSettings {
            png_filter,
            png_level: 1,
            bmp_top_down: true,
            ..Default::default()
        }));
        for s in &settings {
            for (format, alpha) in [
                (Format::Png, true),
                (Format::Png, false),
                (Format::Webp, true),
                (Format::Webp, false),
                (Format::Bmp, false),
            ] {
                let image = sample(alpha);
                let read = load(save(&image, format, s));
                assert!(read.first.image == image, "{format:?} {alpha}");
                assert_eq!(read.format, format.label().to_uppercase());
            }
        }
    }

    #[test]
    fn small_palettes_are_exact() {
        for colors in [1, 2, 3, 4, 5, 16, 17, 255, 256] {
            for clear in [false, true] {
                let image = RgbaImage::from_fn(33, 20, |x, y| {
                    let i = (y * 33 + x) % colors;
                    let a = if clear && i == 0 { 0 } else { 255 };
                    Rgba([i as u8, 255 - i as u8, (i * 7) as u8, a])
                });
                for format in [Format::Png, Format::Gif] {
                    let bytes = save(&image, format, &SaveSettings::default());
                    if format == Format::Png {
                        assert_eq!(bytes[25], 3, "パレットで保存する");
                    }
                    let read = load(bytes).first.image;
                    let same = read.pixels().zip(image.pixels());
                    // GIF の透明な部分には、色が残らない。
                    let same = same.filter(|(_, p)| format == Format::Png || p[3] != 0);
                    assert!(same.into_iter().all(|(a, b)| a == b), "{format:?} {colors}");
                    assert!(read.pixels().zip(image.pixels()).all(|(a, b)| a[3] == b[3]));
                }
            }
        }
        let gray = RgbaImage::from_fn(300, 2, |x, _| Rgba([x as u8, x as u8, x as u8, 255]));
        let bytes = save(&gray, Format::Png, &SaveSettings::default());
        assert_eq!(bytes[25], 0, "グレイで保存する");
        assert!(load(bytes).first.image == gray);
    }

    fn mean_error(a: &RgbaImage, b: &RgbaImage) -> f64 {
        assert_eq!(a.dimensions(), b.dimensions());
        let diff = a
            .iter()
            .zip(b.iter())
            .map(|(a, b)| f64::from(a.abs_diff(*b)));
        diff.sum::<f64>() / a.len() as f64
    }

    #[test]
    fn jpeg_and_gif_stay_close() {
        let image = RgbaImage::from_fn(160, 120, |x, y| {
            Rgba([(x + 40) as u8, (y * 2) as u8, 200 - x as u8, 255])
        });
        for (progressive, subsampling) in [(false, false), (true, false), (true, true)] {
            let s = SaveSettings {
                jpeg_progressive: progressive,
                jpeg_subsampling: subsampling,
                ..Default::default()
            };
            let bytes = save(&image, Format::Jpeg, &s);
            let marker = if progressive { 0xc2 } else { 0xc0 };
            assert!(bytes.windows(2).any(|w| w == [0xff, marker]));
            assert!(mean_error(&load(bytes).first.image, &image) < 2.0);
        }
        for gif_dither in [false, true] {
            let s = SaveSettings {
                gif_dither,
                ..Default::default()
            };
            let read = load(save(&image, Format::Gif, &s)).first.image;
            assert!(mean_error(&read, &image) < 6.0, "{gif_dither}");
        }
    }

    #[test]
    fn transparency_follows_the_setting() {
        let image = RgbaImage::from_fn(2, 1, |x, _| match x {
            0 => Rgba([10, 20, 30, 255]),
            _ => Rgba([0, 0, 0, 0]),
        });
        let mut s = SaveSettings {
            transparency: Transparency::Fill,
            fill_color: [1, 2, 3],
            ..Default::default()
        };
        for format in [Format::Png, Format::Gif, Format::Webp, Format::Bmp] {
            let read = load(save(&image, format, &s)).first.image;
            assert_eq!(read.get_pixel(1, 0).0, [1, 2, 3, 255], "{format:?}");
        }
        s.transparency = Transparency::Color;
        s.transparent_color = [10, 20, 30];
        for format in [Format::Png, Format::Gif, Format::Webp] {
            let read = load(save(&image, format, &s)).first.image;
            assert!(read.pixels().all(|p| p[3] == 0), "{format:?}");
        }
    }

    #[test]
    fn metadata_and_dpi_are_carried_over() {
        let dir = tempfile::tempdir().unwrap();
        let metadata = Metadata {
            exif: Some(metadata::tests::sample_exif(true)),
            xmp: Some(b"<x:xmpmeta tiff:Orientation=\"6\"/>".to_vec()),
            comments: vec![b"hello".to_vec(), "ねこ".as_bytes().to_vec()],
            png_text: vec![(*b"tEXt", b"Title\0cat".to_vec())],
        };
        let image = sample(false);
        for format in Format::ALL {
            let content = Content {
                image: &image,
                profile: None,
                dpi: Some((300.0, 300.0)),
                metadata: Some(&metadata),
            };
            let bytes = encode(&content, format, &SaveSettings::default()).unwrap();
            let read = Metadata::read(&bytes);
            let holds = format.has_alpha() || format == Format::Jpeg;
            let expected = metadata.adapted(61, 47, Some((300.0, 300.0)));
            if holds && format != Format::Gif {
                assert_eq!(read.exif, expected.exif, "{format:?}");
                assert_eq!(read.xmp, expected.xmp, "{format:?}");
            }
            if holds && format != Format::Webp {
                assert_eq!(read.comments, metadata.comments, "{format:?}");
            }
            if format == Format::Png {
                assert_eq!(read.png_text, metadata.png_text);
            }
            let path = dir.path().join("x");
            std::fs::write(&path, &bytes).unwrap();
            // GIF と WebP には、解像度を書くところが無い。
            if !matches!(format, Format::Gif | Format::Webp) {
                let (x, y) = crate::print::dpi_of(&path);
                assert!((x - 300.0).abs() < 0.1 && (y - 300.0).abs() < 0.1);
            }
            let read = load(bytes).first.image;
            assert_eq!(read.dimensions(), (61, 47), "向きは画素に入っている");
        }
    }

    #[test]
    fn profiles_are_embedded_or_applied() {
        let color = ColorProfile::new_display_p3();
        let icc = color.encode().unwrap();
        let profile = Profile { icc, color };
        let image = RgbaImage::from_pixel(8, 8, Rgba([200, 60, 30, 255]));
        let mut shown = image.clone();
        color::rgba_to_srgb(&mut shown, &profile.color);
        assert_ne!(shown, image);
        for format in Format::ALL {
            let content = Content {
                image: &image,
                profile: Some(&profile),
                dpi: None,
                metadata: None,
            };
            let bytes = encode(&content, format, &SaveSettings::default()).unwrap();
            // 表示用に直した色は、どの形式で保存しても変わらない。
            let read = load(bytes).first.image;
            assert!(mean_error(&read, &shown) < 2.0, "{format:?}");
        }
    }

    #[test]
    fn webp_keeps_the_resolution_without_other_metadata() {
        let content = Content {
            image: &RgbaImage::new(4, 4),
            profile: None,
            dpi: Some((300.0, 150.0)),
            metadata: None,
        };
        let bytes = encode(&content, Format::Webp, &SaveSettings::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.webp");
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(crate::print::known_dpi(&path), Some((300.0, 150.0)));
    }

    #[test]
    fn failures_leave_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, b"old").unwrap();
        let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        write(&path, b"new", Some(time)).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), time);

        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&path, permissions.clone()).unwrap();
        assert_eq!(write(&path, b"no", None), Err(Failure::ReadOnly));
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        #[expect(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&path, permissions).unwrap();

        // 置き換えられないとき（同じ名前のフォルダー）は、書きかけのファイルを残さない。
        let folder = dir.path().join("b.png");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("inside"), b"").unwrap();
        assert!(write(&folder, b"no", None).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn links_and_permissions_are_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (real, link) = (dir.path().join("real.png"), dir.path().join("link.png"));
        std::fs::write(&real, b"old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, b"new", None).unwrap();
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"new");
        let mode = std::fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
    }

    #[test]
    fn sizes_over_the_limit_are_refused() {
        let content = Content {
            image: &RgbaImage::new(70_000, 1),
            profile: None,
            dpi: None,
            metadata: None,
        };
        let s = SaveSettings::default();
        assert_eq!(
            encode(&content, Format::Jpeg, &s),
            Err(Failure::TooLarge(Format::Jpeg, 65_535))
        );
        assert!(encode(&content, Format::Png, &s).is_ok());
    }

    #[test]
    fn the_extension_decides_the_format() {
        assert_eq!(Format::of(Path::new("a.JPG")), Some(Format::Jpeg));
        assert_eq!(Format::of(Path::new("a.svg")), None);
        assert_eq!(Format::of(Path::new("a")), None);
    }
}
