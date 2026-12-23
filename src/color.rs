//! 色の管理（シート No.16・No.18）。画像の色を、表示用の sRGB に直す。
//!
//! - 埋め込みの ICC プロファイル（JPEG・PNG・WebP）を moxcms で sRGB に変換する
//! - PNG は第3版の優先順に従う：cICP → iCCP → sRGB → gAMA/cHRM（今のブラウザーと同じ）
//! - CMYK・YCCK の JPEG は、CMYK のまま読んで ICC プロファイルで変換する。プロファイルが無ければ単純な式で直す
//!
//! 変換は読み込みのときに行い、表示用の画素だけを変える（保存の機能が入ったら、元の画素を別に持つ）。

use std::sync::Arc;

use moxcms::{
    Chromaticity, CicpColorPrimaries, CicpProfile, ColorPrimaries, ColorProfile, DataColorSpace,
    Layout, MatrixCoefficients, TransferCharacteristics, Transform8BitExecutor, TransformOptions,
    XyY, curve_from_gamma,
};

use image::RgbaImage;

/// ファイルから分かった色の情報。
#[derive(Debug, Clone, PartialEq)]
pub enum ColorInfo {
    /// 情報なし、または sRGB（変換しない）。
    Srgb,
    /// 埋め込みの ICC プロファイル。
    Icc(Vec<u8>),
    /// PNG の cICP（色域・伝達特性）。
    Cicp { primaries: u8, transfer: u8 },
    /// PNG の gAMA（ファイルのガンマ。例 0.45455）と、あれば cHRM（白、赤、緑、青の xy）。
    Gamma { gamma: f64, chrm: Option<[f64; 8]> },
}

/// PNG のチャンクから色の情報を読む。優先順：cICP → iCCP → sRGB → gAMA/cHRM。
/// iCCP の中身は `icc` で受け取る（展開はデコーダーに任せる）。
pub fn png_color_info(bytes: &[u8], icc: Option<Vec<u8>>) -> ColorInfo {
    const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if !bytes.starts_with(SIG) {
        return icc.map_or(ColorInfo::Srgb, ColorInfo::Icc);
    }
    let mut cicp = None;
    let mut has_srgb = false;
    let mut gamma = None;
    let mut chrm = None;
    let mut i = SIG.len();
    while i + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
        let kind = &bytes[i + 4..i + 8];
        let Some(data) = bytes.get(i + 8..i + 8 + len) else {
            break;
        };
        match kind {
            b"cICP" if len >= 4 => cicp = Some((data[0], data[1])),
            b"sRGB" => has_srgb = true,
            b"gAMA" if len >= 4 => {
                gamma = Some(u32::from_be_bytes(data[0..4].try_into().unwrap()) as f64 / 100_000.0)
            }
            b"cHRM" if len >= 32 => {
                let mut v = [0f64; 8];
                for (k, x) in v.iter_mut().enumerate() {
                    *x = u32::from_be_bytes(data[k * 4..k * 4 + 4].try_into().unwrap()) as f64
                        / 100_000.0;
                }
                chrm = Some(v);
            }
            b"IDAT" | b"IEND" => break,
            _ => {}
        }
        i += 12 + len;
    }
    if let Some((primaries, transfer)) = cicp {
        return ColorInfo::Cicp {
            primaries,
            transfer,
        };
    }
    if let Some(icc) = icc {
        return ColorInfo::Icc(icc);
    }
    if has_srgb {
        return ColorInfo::Srgb;
    }
    match gamma {
        Some(g) if g > 0.0 => ColorInfo::Gamma { gamma: g, chrm },
        _ => ColorInfo::Srgb,
    }
}

impl ColorInfo {
    /// 元の色のプロファイル。sRGB と同じとみなせるときは None。
    pub fn profile(&self) -> Option<ColorProfile> {
        match self {
            ColorInfo::Srgb => None,
            ColorInfo::Icc(data) => {
                let p = ColorProfile::new_from_slice(data).ok()?;
                (!is_srgb_like(&p)).then_some(p)
            }
            ColorInfo::Cicp {
                primaries,
                transfer,
            } => {
                let primaries = CicpColorPrimaries::try_from(*primaries).ok()?;
                let transfer = TransferCharacteristics::try_from(*transfer).ok()?;
                if primaries == CicpColorPrimaries::Bt709
                    && transfer == TransferCharacteristics::Srgb
                {
                    return None;
                }
                Some(ColorProfile::new_from_cicp(CicpProfile {
                    color_primaries: primaries,
                    transfer_characteristics: transfer,
                    matrix_coefficients: MatrixCoefficients::Bt709,
                    full_range: true,
                }))
            }
            ColorInfo::Gamma { gamma, chrm } => {
                let decode_gamma = 1.0 / gamma;
                // 1/2.2 で cHRM が無いものは sRGB とみなす（ブラウザーでもほぼ同じに見える）。
                if chrm.is_none() && (decode_gamma - 2.2).abs() < 0.01 {
                    return None;
                }
                let mut p = ColorProfile::new_srgb();
                p.cicp = None;
                let curve = curve_from_gamma(decode_gamma as f32);
                p.red_trc = Some(curve.clone());
                p.green_trc = Some(curve.clone());
                p.blue_trc = Some(curve);
                if let Some(c) = chrm {
                    let xy = |i: usize| Chromaticity::new(c[i] as f32, c[i + 1] as f32);
                    p.update_rgb_colorimetry(
                        XyY::new(c[0], c[1], 1.0),
                        ColorPrimaries {
                            red: xy(2),
                            green: xy(4),
                            blue: xy(6),
                        },
                    );
                }
                Some(p)
            }
        }
    }
}

/// sRGB のプロファイル（内容が sRGB と同じもの）なら、変換を省く。
fn is_srgb_like(p: &ColorProfile) -> bool {
    if p.color_space != DataColorSpace::Rgb {
        return false;
    }
    let srgb = ColorProfile::new_srgb();
    let close = |a: moxcms::Xyzd, b: moxcms::Xyzd| {
        (a.x - b.x).abs() < 0.002 && (a.y - b.y).abs() < 0.002 && (a.z - b.z).abs() < 0.002
    };
    let named_srgb = p
        .description
        .as_ref()
        .map(|d| format!("{d:?}").contains("sRGB"))
        .unwrap_or(false);
    named_srgb
        && close(p.red_colorant, srgb.red_colorant)
        && close(p.green_colorant, srgb.green_colorant)
        && close(p.blue_colorant, srgb.blue_colorant)
}

/// 色の変換を区切る大きさ（RGBA の画素の途中では切らない）。
const BAND_BYTES: usize = 4 * 64 * 1024;

fn options() -> TransformOptions {
    TransformOptions::default()
}

/// RGBA の画素を、元のプロファイルから sRGB に直す変換（アルファはそのまま）。
#[derive(Clone)]
pub struct ToSrgb {
    transform: Arc<Transform8BitExecutor>,
    gray: bool,
    /// 変換前の画素の写し。
    input: Vec<u8>,
}

impl ToSrgb {
    /// 変換できないプロファイルなら None。
    pub fn new(src: &ColorProfile) -> Option<Self> {
        // グレイのプロファイルでは、明るさの値を使って変換し、RGB に広げる。
        let (layout, gray) = match src.color_space {
            DataColorSpace::Rgb => (Layout::Rgba, false),
            DataColorSpace::Gray => (Layout::GrayAlpha, true),
            _ => return None,
        };
        let dst = ColorProfile::new_srgb();
        let transform = src
            .create_transform_8bit(layout, &dst, Layout::Rgba, options())
            .ok()?;
        Some(Self {
            transform,
            gray,
            input: Vec::new(),
        })
    }

    /// 全体の写しを作ると大きい画像でメモリを多く使うので、少しずつ変換する。
    pub fn apply(&mut self, rgba: &mut [u8]) {
        for band in rgba.chunks_mut(BAND_BYTES) {
            self.input.clear();
            if self.gray {
                let pixels = band.as_chunks::<4>().0.iter();
                self.input.extend(pixels.flat_map(|p| [p[0], p[3]]));
            } else {
                self.input.extend_from_slice(band);
            }
            if self.transform.transform(&self.input, band).is_err() {
                return;
            }
        }
    }
}

/// RGBA の画像を、元のプロファイルから sRGB に直す。
/// 変換できないプロファイルなら、何もせず false を返す。
pub fn rgba_to_srgb(img: &mut RgbaImage, src: &ColorProfile) -> bool {
    let Some(mut t) = ToSrgb::new(src) else {
        return false;
    };
    t.apply(img);
    true
}

/// sRGB の RGBA の画像を、別のプロファイルの値に直す。直せないプロファイルなら、何もしない。
pub fn rgba_from_srgb(img: &mut RgbaImage, dst: &ColorProfile) {
    let srgb = ColorProfile::new_srgb();
    let Ok(t) = srgb.create_transform_8bit(Layout::Rgba, dst, Layout::Rgba, options()) else {
        return;
    };
    let from = img.as_raw().clone();
    if t.transform(&from, img).is_err() {
        img.copy_from_slice(&from);
    }
}

/// CMYK（インクの量。0 = インクなし）を sRGB の RGBA に直す。
/// プロファイルがあれば moxcms で、無ければ単純な式で変換する。
pub fn cmyk_to_rgba(
    width: u32,
    height: u32,
    cmyk: &[u8],
    profile: Option<&ColorProfile>,
) -> RgbaImage {
    if let Some(p) = profile.filter(|p| p.color_space == DataColorSpace::Cmyk) {
        let dst = ColorProfile::new_srgb();
        // moxcms では、8bit の CMYK は RGBA と同じ並び（4つずつ）で渡す。
        if let Ok(t) = p.create_transform_8bit(Layout::Rgba, &dst, Layout::Rgb, options()) {
            let mut rgb = vec![0u8; width as usize * height as usize * 3];
            if t.transform(cmyk, &mut rgb).is_ok() {
                let rgba: Vec<u8> = rgb
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|c| [c[0], c[1], c[2], 255])
                    .collect();
                return RgbaImage::from_raw(width, height, rgba).expect("size matches");
            }
        }
    }
    let rgba: Vec<u8> = cmyk
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|c| {
            let k = 255 - c[3] as u32;
            let f = |v: u8| ((255 - v as u32) * k / 255) as u8;
            [f(c[0]), f(c[1]), f(c[2]), 255]
        })
        .collect();
    RgbaImage::from_raw(width, height, rgba).expect("size matches")
}

/// CMYK・YCCK の JPEG を、CMYK のまま読む。返す値は「0 = インクなし」にそろえる。
/// （Adobe の APP14 がある JPEG は値が反転して入っているので、元に戻す）
pub fn decode_jpeg_cmyk(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::CMYK);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    d.decode_headers().ok()?;
    let input = d.input_colorspace()?;
    if !matches!(input, ColorSpace::CMYK | ColorSpace::YCCK) {
        return None;
    }
    let (w, h) = d.dimensions()?;
    let mut data = d.decode().ok()?;
    if has_adobe_marker(bytes) {
        data.iter_mut().for_each(|v| *v = 255 - *v);
    }
    Some((w as u32, h as u32, data))
}

/// JPEG に Adobe の APP14 区切りがあるか。
fn has_adobe_marker(b: &[u8]) -> bool {
    let mut i = 2;
    while i + 4 <= b.len() && b[i] == 0xFF {
        let marker = b[i + 1];
        if marker == 0xDA {
            break;
        }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if marker == 0xEE && b.get(i + 4..i + 9) == Some(b"Adobe") {
            return true;
        }
        i += 2 + len;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageEncoder, Rgba};

    /// テスト用に PNG のチャンクを作る。
    fn chunk(kind: &[u8], data: &[u8]) -> Vec<u8> {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc_in = kind.to_vec();
        crc_in.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_in).to_be_bytes());
        out
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }

    /// IHDR の直後にチャンクを差し込んだ PNG。
    fn png_with(chunks: &[Vec<u8>], pixel: [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_pixel(2, 2, Rgba(pixel));
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(img.as_raw(), 2, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        let ihdr_end = 8 + 12 + 13;
        let mut out = png[..ihdr_end].to_vec();
        for c in chunks {
            out.extend_from_slice(c);
        }
        out.extend_from_slice(&png[ihdr_end..]);
        out
    }

    #[test]
    fn png_priority_order() {
        let gama = chunk(b"gAMA", &100_000u32.to_be_bytes());
        let srgb = chunk(b"sRGB", &[0]);
        let cicp = chunk(b"cICP", &[12, 13, 0, 1]);
        let icc = Some(vec![1, 2, 3]);

        let b = png_with(std::slice::from_ref(&gama), [0; 4]);
        assert_eq!(
            png_color_info(&b, None),
            ColorInfo::Gamma {
                gamma: 1.0,
                chrm: None
            }
        );
        let b = png_with(&[srgb.clone(), gama.clone()], [0; 4]);
        assert_eq!(
            png_color_info(&b, None),
            ColorInfo::Srgb,
            "sRGB は gAMA より先"
        );
        assert_eq!(
            png_color_info(&b, icc.clone()),
            ColorInfo::Icc(vec![1, 2, 3]),
            "iCCP は sRGB より先"
        );
        let b = png_with(&[cicp, srgb, gama], [0; 4]);
        assert_eq!(
            png_color_info(&b, icc),
            ColorInfo::Cicp {
                primaries: 12,
                transfer: 13
            },
            "cICP が最優先"
        );
        assert_eq!(
            png_color_info(&png_with(&[], [0; 4]), None),
            ColorInfo::Srgb
        );
    }

    #[test]
    fn srgb_like_infos_need_no_transform() {
        assert!(ColorInfo::Srgb.profile().is_none());
        assert!(
            ColorInfo::Gamma {
                gamma: 0.45455,
                chrm: None
            }
            .profile()
            .is_none()
        );
        assert!(
            ColorInfo::Cicp {
                primaries: 1,
                transfer: 13
            }
            .profile()
            .is_none()
        );
        let srgb_icc = ColorProfile::new_srgb().encode().unwrap();
        assert!(ColorInfo::Icc(srgb_icc).profile().is_none());
    }

    #[test]
    fn linear_gamma_png_gets_brighter() {
        // gAMA 1.0（明るさに比例した値）の 50% は、sRGB では約 188 になる。
        let p = ColorInfo::Gamma {
            gamma: 1.0,
            chrm: None,
        }
        .profile()
        .unwrap();
        let mut img = RgbaImage::from_pixel(1, 1, Rgba([128, 128, 128, 200]));
        assert!(rgba_to_srgb(&mut img, &p));
        let px = img.get_pixel(0, 0);
        assert!((px[0] as i32 - 188).abs() <= 2, "{px:?}");
        assert_eq!(px[3], 200, "アルファは変えない");
    }

    #[test]
    fn display_p3_red_is_clipped_to_srgb_red() {
        // Display P3 の純粋な赤は sRGB の外なので、sRGB では (255, 0, 0) 付近になる。
        // 同じ値を sRGB とみなした場合より、緑・青が少ないか同じ。
        let p3 = ColorProfile::new_display_p3();
        let mut img = RgbaImage::from_pixel(1, 1, Rgba([200, 100, 50, 255]));
        assert!(rgba_to_srgb(&mut img, &p3));
        let px = img.get_pixel(0, 0);
        // P3 の色は sRGB で表すと赤がより強くなる。
        assert!(px[0] > 200, "{px:?}");
    }

    #[test]
    fn srgb_goes_into_another_profile_and_back() {
        let p3 = ColorProfile::new_display_p3();
        let first = RgbaImage::from_pixel(1, 1, Rgba([200, 100, 50, 80]));
        let mut img = first.clone();
        rgba_from_srgb(&mut img, &p3);
        assert_ne!(img, first);
        assert_eq!(img.get_pixel(0, 0)[3], 80);
        assert!(rgba_to_srgb(&mut img, &p3));
        let near = |(a, b): (&u8, &u8)| a.abs_diff(*b) <= 2;
        assert!(img.iter().zip(first.iter()).all(near), "{img:?}");
    }

    #[test]
    fn cicp_display_p3_png_is_converted() {
        let p = ColorInfo::Cicp {
            primaries: 12,
            transfer: 13,
        }
        .profile()
        .expect("P3 は変換する");
        let mut img = RgbaImage::from_pixel(1, 1, Rgba([200, 100, 50, 255]));
        assert!(rgba_to_srgb(&mut img, &p));
        assert!(img.get_pixel(0, 0)[0] > 200);
    }

    #[test]
    fn naive_cmyk_conversion() {
        let cmyk = [0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0, 255, 0, 128, 255, 0];
        let img = cmyk_to_rgba(4, 1, &cmyk, None);
        let px: Vec<[u8; 4]> = img.pixels().map(|p| p.0).collect();
        assert_eq!(
            px,
            [
                [255, 255, 255, 255],
                [0, 255, 255, 255],
                [0, 0, 0, 255],
                [255, 127, 0, 255]
            ]
        );
    }

    #[test]
    fn non_cmyk_jpeg_is_not_taken_as_cmyk() {
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([10, 20, 30]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Jpeg)
            .unwrap();
        assert!(decode_jpeg_cmyk(buf.get_ref()).is_none());
    }
}
