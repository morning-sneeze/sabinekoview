//! ファイルの終わりまでそろっているかの確認。
//! 途中で切れた画像でも、デコーダーは読めた部分だけを返すことがある（特にJPEG）。
//! そのときに「一部が欠けています」と知らせるため、ファイルの構造を軽く調べる。

use image::ImageFormat;

/// ファイルが途中で切れているように見えれば true。分からない形式では false。
pub fn looks_truncated(bytes: &[u8], format: ImageFormat) -> bool {
    match format {
        ImageFormat::Jpeg => jpeg_truncated(bytes),
        ImageFormat::Png => png_truncated(bytes),
        ImageFormat::Gif => gif_truncated(bytes),
        ImageFormat::WebP => webp_truncated(bytes),
        ImageFormat::Bmp => bmp_truncated(bytes),
        _ => false,
    }
}

/// JPEG：最初の SOS までは区切りの長さで飛ばし（Exif の縮小画像の EOI に惑わされないため）、
/// そのあとに EOI（FF D9）があるかを見る。圧縮データの中の FF は必ず 00 か RST が続くので、
/// FF D9 は本物の終わりの印。EOI のあとに付け足されたデータ（動く写真など）は気にしない。
fn jpeg_truncated(b: &[u8]) -> bool {
    if b.len() < 4 || b[0] != 0xFF || b[1] != 0xD8 {
        return false;
    }
    let mut i = 2;
    loop {
        // 区切りの前の詰め物の FF を飛ばす。
        while i < b.len() && b[i] == 0xFF && i + 1 < b.len() && b[i + 1] == 0xFF {
            i += 1;
        }
        if i + 1 >= b.len() {
            return true;
        }
        if b[i] != 0xFF {
            return false; // 構造が読めない。判断しない。
        }
        let marker = b[i + 1];
        match marker {
            0xD9 => return false, // SOS の前に EOI（画像なし）。デコーダーに任せる。
            0xD0..=0xD7 | 0x01 => {
                i += 2;
                continue;
            }
            _ => {}
        }
        if i + 3 >= b.len() {
            return true;
        }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        let next = i + 2 + len;
        if next > b.len() {
            return true;
        }
        if marker == 0xDA {
            return !b[next..].windows(2).any(|w| w == [0xFF, 0xD9]);
        }
        i = next;
    }
}

/// PNG：チャンクを順にたどり、IEND まで届くかを見る。
fn png_truncated(b: &[u8]) -> bool {
    const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if !b.starts_with(SIG) {
        return false;
    }
    let mut i = SIG.len();
    while i + 8 <= b.len() {
        let len = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let kind = &b[i + 4..i + 8];
        let end = i + 12 + len;
        if end > b.len() {
            return true;
        }
        if kind == b"IEND" {
            return false;
        }
        i = end;
    }
    true
}

/// GIF：最後が終わりの印（0x3B）か。後ろの 00 の詰め物は許す。
fn gif_truncated(b: &[u8]) -> bool {
    if !b.starts_with(b"GIF8") {
        return false;
    }
    let trimmed = b
        .iter()
        .rposition(|&x| x != 0)
        .map_or(&b[..0], |p| &b[..=p]);
    trimmed.last() != Some(&0x3B)
}

/// WebP：RIFF の大きさの欄と、実際のファイルの大きさを比べる。
fn webp_truncated(b: &[u8]) -> bool {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WEBP" {
        return false;
    }
    let size = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
    b.len() < 8 + size
}

/// BMP：無圧縮なら、画素データの始まり＋行の大きさ×高さ にファイルが届いているか。
fn bmp_truncated(b: &[u8]) -> bool {
    if b.len() < 34 || &b[0..2] != b"BM" {
        return false;
    }
    let rd32 = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let offset = rd32(10) as usize;
    let header = rd32(14);
    if header < 40 {
        return false; // 古い OS/2 形式は調べない。
    }
    let width = rd32(18) as i32 as i64;
    let height = (rd32(22) as i32 as i64).abs();
    let bpp = u16::from_le_bytes([b[28], b[29]]) as i64;
    let compression = rd32(30);
    // 0 = BI_RGB, 3 = BI_BITFIELDS, 6 = BI_ALPHABITFIELDS（どれも無圧縮）
    if !matches!(compression, 0 | 3 | 6) || width <= 0 || bpp == 0 {
        return false;
    }
    let row = (width * bpp + 31) / 32 * 4;
    let need = offset as i64 + row * height;
    (b.len() as i64) < need
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, RgbImage, RgbaImage};
    use std::io::Cursor;

    fn encode(fmt: ImageFormat) -> Vec<u8> {
        let mut img = RgbaImage::new(64, 48);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = image::Rgba([(x * 4) as u8, (y * 5) as u8, ((x ^ y) * 3) as u8, 255]);
        }
        let img = if fmt == ImageFormat::Jpeg {
            DynamicImage::ImageRgb8(RgbImage::from_fn(64, 48, |x, y| {
                image::Rgb([(x * 4) as u8, (y * 5) as u8, ((x ^ y) * 3) as u8])
            }))
        } else {
            DynamicImage::ImageRgba8(img)
        };
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, fmt).unwrap();
        out.into_inner()
    }

    #[test]
    fn complete_files_are_not_truncated() {
        for fmt in [
            ImageFormat::Jpeg,
            ImageFormat::Png,
            ImageFormat::Gif,
            ImageFormat::WebP,
            ImageFormat::Bmp,
        ] {
            let b = encode(fmt);
            assert!(!looks_truncated(&b, fmt), "{fmt:?}");
        }
    }

    #[test]
    fn cut_files_are_truncated() {
        for fmt in [
            ImageFormat::Jpeg,
            ImageFormat::Png,
            ImageFormat::Gif,
            ImageFormat::WebP,
            ImageFormat::Bmp,
        ] {
            let b = encode(fmt);
            let cut = &b[..b.len() * 2 / 3];
            assert!(looks_truncated(cut, fmt), "{fmt:?}");
        }
    }

    #[test]
    fn jpeg_with_trailing_data_is_complete() {
        let mut b = encode(ImageFormat::Jpeg);
        b.extend_from_slice(b"\x00\x00\x00\x18ftypmp42 trailing video data");
        assert!(!looks_truncated(&b, ImageFormat::Jpeg));
    }

    #[test]
    fn unrelated_bytes_are_not_judged() {
        assert!(!looks_truncated(b"hello", ImageFormat::Jpeg));
        assert!(!looks_truncated(b"hello", ImageFormat::Png));
        assert!(!looks_truncated(b"", ImageFormat::Gif));
    }
}
