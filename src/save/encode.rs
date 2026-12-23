//! 形式ごとの、ファイルの中身の作り方。

use std::borrow::Cow;
use std::collections::HashMap;

use color_quant::NeuQuant;
use image::RgbaImage;

use super::metadata::{
    EXIF_HEADER, Metadata, PNG_COMMENT, PNG_UTF8_COMMENT, PNG_XMP_HEADER, XMP_HEADER,
};
use super::{PngFilter, SaveSettings};

/// 画素のほかに入れるもの。
pub struct Extra<'a> {
    pub icc: Option<&'a [u8]>,
    pub dpi: Option<(f32, f32)>,
    pub metadata: Metadata,
}

const METERS_PER_INCH: f32 = 0.0254;

/// 1メートルあたりの画素数。
fn per_meter(dpi: (f32, f32)) -> (u32, u32) {
    let n = |v: f32| (v / METERS_PER_INCH).round().max(1.0) as u32;
    (n(dpi.0), n(dpi.1))
}

fn rgb(image: &RgbaImage) -> Vec<u8> {
    let pixels = image.as_raw().as_chunks::<4>().0.iter();
    pixels.flat_map(|&[r, g, b, _]| [r, g, b]).collect()
}

fn is_gray(image: &RgbaImage) -> bool {
    image.pixels().all(|p| p[0] == p[1] && p[1] == p[2])
}

/// 24 ビットの BMP。
pub fn bmp(image: &RgbaImage, extra: &Extra, s: &SaveSettings) -> Vec<u8> {
    const HEADERS: u32 = 14 + 40;
    let (width, height) = image.dimensions();
    let stride = (width as usize * 3).next_multiple_of(4);
    let size = stride * height as usize;
    // 4 GB を超えると、大きさの欄には入らない（読む側は、縦と横から計算する）。
    let field = |n: usize| u32::try_from(n).unwrap_or(0).to_le_bytes();
    let (x, y) = extra.dpi.map_or((0, 0), per_meter);
    let mut out = Vec::with_capacity(HEADERS as usize + size);
    out.extend(b"BM");
    out.extend(field(HEADERS as usize + size));
    out.extend([0; 4]);
    out.extend(HEADERS.to_le_bytes());
    out.extend(40u32.to_le_bytes());
    out.extend(width.to_le_bytes());
    let signed = if s.bmp_top_down { -1 } else { 1 } * height as i32;
    out.extend(signed.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(24u16.to_le_bytes());
    out.extend([0; 4]); // 圧縮しない
    out.extend(field(size));
    out.extend(x.to_le_bytes());
    out.extend(y.to_le_bytes());
    out.extend([0; 8]);
    let mut add = |row: &[u8]| {
        let pixels = row.as_chunks::<4>().0.iter();
        out.extend(pixels.flat_map(|&[r, g, b, _]| [b, g, r]));
        out.resize(out.len() + stride - row.len() / 4 * 3, 0);
    };
    let rows = image.as_raw().chunks_exact(width as usize * 4);
    if s.bmp_top_down {
        rows.for_each(&mut add);
    } else {
        rows.rev().for_each(&mut add);
    }
    out
}

pub fn jpeg(image: &RgbaImage, extra: Extra, s: &SaveSettings) -> Result<Vec<u8>, String> {
    use jpeg_encoder::{ChromaSubsamplingMethod, ColorType, Encoder, PixelDensity, SamplingFactor};
    let (width, height) = (image.width() as u16, image.height() as u16);
    let mut out = Vec::new();
    let mut encoder = Encoder::new(&mut out, s.jpeg_quality.clamp(1, 100));
    encoder.set_progressive(s.jpeg_progressive);
    encoder.set_optimized_huffman_tables(true);
    encoder.set_sampling_factor(match s.jpeg_subsampling {
        true => SamplingFactor::R_4_2_0,
        false => SamplingFactor::R_4_4_4,
    });
    encoder.set_chroma_subsampling_method(ChromaSubsamplingMethod::Average);
    if let Some((x, y)) = extra.dpi {
        let n = |v: f32| v.round().clamp(1.0, 65_535.0) as u16;
        encoder.set_density(PixelDensity {
            density: (n(x), n(y)),
            unit: jpeg_encoder::PixelDensityUnit::Inches,
        });
    }
    let meta = extra.metadata;
    // 1つにつき 64 KB まで。入らないものは引き継げない。
    let mut add = |header: &[u8], data: Option<Vec<u8>>| -> Result<(), String> {
        let Some(data) = data.filter(|d| header.len() + d.len() <= 65_533) else {
            return Ok(());
        };
        let segment = [header, &data].concat();
        encoder
            .add_app_segment(1, segment)
            .map_err(|e| e.to_string())
    };
    add(EXIF_HEADER, meta.exif)?;
    add(XMP_HEADER, meta.xmp)?;
    if let Some(icc) = extra.icc {
        encoder.add_icc_profile(icc).map_err(|e| e.to_string())?;
    }
    let result = if extra.icc.is_none() && is_gray(image) {
        let gray: Vec<u8> = image.pixels().map(|p| p[0]).collect();
        encoder.encode(&gray, width, height, ColorType::Luma)
    } else {
        encoder.encode(image.as_raw(), width, height, ColorType::Rgba)
    };
    result.map_err(|e| e.to_string())?;
    // コメントは、先頭の APP0（JFIF）のすぐ後ろに入れる。
    let mut comments = Vec::new();
    for c in meta.comments.iter().filter(|c| c.len() <= 65_533) {
        comments.extend([0xff, 0xfe]);
        comments.extend((c.len() as u16 + 2).to_be_bytes());
        comments.extend(c);
    }
    if !comments.is_empty() {
        let first = match out.get(2..6) {
            Some(&[0xff, 0xe0, a, b]) => 4 + usize::from(u16::from_be_bytes([a, b])),
            _ => 2,
        };
        out.splice(first..first, comments);
    }
    Ok(out)
}

/// 使っている色が `max` 色以下なら、色の表と、画素ごとの番号。
fn exact_palette(image: &RgbaImage, max: usize) -> Option<(Vec<[u8; 4]>, Vec<u8>)> {
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut numbers = HashMap::new();
    let mut indices = Vec::with_capacity(image.as_raw().len() / 4);
    let mut last = ([0; 4], None);
    for &p in image.as_raw().as_chunks::<4>().0 {
        // 同じ色が続くことが多い。
        let index = match last {
            (color, Some(i)) if color == p => i,
            _ => {
                let next = palette.len();
                let i = *numbers.entry(p).or_insert(next);
                if i == next {
                    if next == max {
                        return None;
                    }
                    palette.push(p);
                }
                i as u8
            }
        };
        last = (p, Some(index));
        indices.push(index);
    }
    Some((palette, indices))
}

/// 番号を、1つあたり `bits` ビットに詰める（行の終わりは、1バイトにそろえる）。
fn pack(indices: &[u8], width: usize, bits: u8) -> Cow<'_, [u8]> {
    if bits == 8 {
        return indices.into();
    }
    let per_byte = usize::from(8 / bits);
    let rows = indices.chunks_exact(width);
    let bytes = rows.flat_map(|row| {
        row.chunks(per_byte).map(|c| {
            let shifts = (0..8 / bits).map(|i| 8 - bits * (i + 1));
            c.iter().zip(shifts).fold(0, |b, (v, s)| b | (v << s))
        })
    });
    Cow::Owned(bytes.collect())
}

pub fn png(image: &RgbaImage, extra: &Extra, s: &SaveSettings) -> Result<Vec<u8>, String> {
    use png::{BitDepth, ColorType, Filter};
    let (width, height) = image.dimensions();
    let mut info = png::Info::with_size(width, height);
    info.icc_profile = extra.icc.map(Cow::Borrowed);
    info.bit_depth = BitDepth::Eight;
    let opaque = image.pixels().all(|p| p[3] == 255);
    // 画素を変えずに、いちばん小さくなる持ち方を選ぶ。
    let mut data: Cow<[u8]>;
    if let Some((palette, indices)) = exact_palette(image, 256) {
        info.color_type = ColorType::Indexed;
        let (bits, depth) = match palette.len() {
            0..=2 => (1, BitDepth::One),
            3..=4 => (2, BitDepth::Two),
            5..=16 => (4, BitDepth::Four),
            _ => (8, BitDepth::Eight),
        };
        info.bit_depth = depth;
        data = Cow::Owned(pack(&indices, width as usize, bits).into_owned());
        let colors = palette.iter().flat_map(|&[r, g, b, _]| [r, g, b]);
        info.palette = Some(colors.collect());
        if !opaque {
            info.trns = Some(palette.iter().map(|c| c[3]).collect());
        }
        // グレイの階調は、色の表より、グレイのほうが縮む。
        if bits == 8 && opaque && extra.icc.is_none() && is_gray(image) {
            info.color_type = ColorType::Grayscale;
            info.palette = None;
            data = image.pixels().map(|p| p[0]).collect();
        }
    } else if opaque {
        info.color_type = ColorType::Rgb;
        data = rgb(image).into();
    } else {
        info.color_type = ColorType::Rgba;
        data = image.as_raw().into();
    }
    info.pixel_dims = extra.dpi.map(per_meter).map(|(x, y)| png::PixelDimensions {
        xppu: x,
        yppu: y,
        unit: png::Unit::Meter,
    });
    let filter = match (s.png_filter, info.color_type) {
        // 色の番号は、隣との差に意味がない。
        (PngFilter::Auto, ColorType::Indexed) | (PngFilter::None, _) => Filter::NoFilter,
        (PngFilter::Auto, _) => Filter::Adaptive,
        (PngFilter::Sub, _) => Filter::Sub,
        (PngFilter::Up, _) => Filter::Up,
        (PngFilter::Average, _) => Filter::Avg,
        (PngFilter::Paeth, _) => Filter::Paeth,
    };
    let mut out = Vec::new();
    let write = |out: &mut Vec<u8>| -> Result<(), png::EncodingError> {
        let mut encoder = png::Encoder::with_info(out, info)?;
        encoder.set_deflate_compression(match s.png_level {
            0 => png::DeflateCompression::NoCompression,
            n => png::DeflateCompression::Level(n.min(9)),
        });
        encoder.set_filter(filter);
        let mut writer = encoder.write_header()?;
        let meta = &extra.metadata;
        if let Some(exif) = &meta.exif {
            writer.write_chunk(png::chunk::eXIf, exif)?;
        }
        if let Some(xmp) = &meta.xmp {
            writer.write_chunk(png::chunk::iTXt, &[PNG_XMP_HEADER, xmp].concat())?;
        }
        for c in &meta.comments {
            // tEXt に入れられるのは、決まった文字だけ。
            if c.is_ascii() || std::str::from_utf8(c).is_err() {
                writer.write_chunk(png::chunk::tEXt, &[PNG_COMMENT, c].concat())?;
            } else {
                writer.write_chunk(png::chunk::iTXt, &[PNG_UTF8_COMMENT, c].concat())?;
            }
        }
        for (kind, text) in &meta.png_text {
            writer.write_chunk(png::chunk::ChunkType(*kind), text)?;
        }
        writer.write_image_data(&data)?;
        writer.finish()
    };
    write(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn webp(image: &RgbaImage, extra: Extra) -> Result<Vec<u8>, String> {
    use image_webp::{ColorType, WebPEncoder};
    let mut out = Vec::new();
    let mut encoder = WebPEncoder::new(&mut out);
    if let Some(icc) = extra.icc {
        encoder.set_icc_profile(icc.to_vec());
    }
    if let Some(exif) = extra.metadata.exif {
        encoder.set_exif_metadata(exif);
    }
    if let Some(xmp) = extra.metadata.xmp {
        encoder.set_xmp_metadata(xmp);
    }
    let (width, height) = image.dimensions();
    let result = if image.pixels().all(|p| p[3] == 255) {
        encoder.encode(&rgb(image), width, height, ColorType::Rgb8)
    } else {
        encoder.encode(image.as_raw(), width, height, ColorType::Rgba8)
    };
    result.map_err(|e| e.to_string())?;
    Ok(out)
}

/// この透明度（0〜255）より小さい画素は、GIF では透明にする。
const GIF_ALPHA: u8 = 128;
/// 色を選ぶときに調べる画素の数の目安。
const SAMPLES: usize = 500_000;

pub fn gif(image: &RgbaImage, extra: &Extra, s: &SaveSettings) -> Result<Vec<u8>, String> {
    let (width, height) = image.dimensions();
    let mut image = image.clone();
    // 半透明にはできないので、透明か、下の色と混ぜた不透明にする。
    let mut clear = false;
    for p in image.pixels_mut().filter(|p| p[3] < GIF_ALPHA) {
        p.0 = [0; 4];
        clear = true;
    }
    for p in image.pixels_mut().filter(|p| p[3] != 0 && p[3] != 255) {
        let a = u32::from(p[3]);
        for (c, back) in p.0.iter_mut().zip(s.fill_color) {
            *c = ((u32::from(*c) * a + u32::from(back) * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
    let (palette, indices) = match exact_palette(&image, 256) {
        Some(exact) => exact,
        None => reduce_colors(&image, 256 - usize::from(clear), s.gif_dither),
    };
    let transparent = palette.iter().position(|c| c[3] == 0).map(|i| i as u8);
    let mut colors: Vec<u8> = palette.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect();
    // 色の表の大きさは、2, 4, 8 … 256 のどれか。
    colors.resize(palette.len().max(2).next_power_of_two() * 3, 0);

    let mut out = Vec::new();
    let write = |out: &mut Vec<u8>| -> Result<(), gif::EncodingError> {
        let (w, h) = (width as u16, height as u16);
        let mut encoder = gif::Encoder::new(out, w, h, &colors)?;
        for c in &extra.metadata.comments {
            let parts: Vec<&[u8]> = c.chunks(255).collect();
            let kind = gif::AnyExtension(gif::Extension::Comment as u8);
            encoder.write_raw_extension(kind, &parts)?;
        }
        encoder.write_frame(&gif::Frame {
            width: w,
            height: h,
            transparent,
            buffer: indices.into(),
            ..Default::default()
        })?;
        encoder.into_inner().map(|_| ())
    };
    write(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// 多くても `max` 色に減らす。透明な部分があれば、色の表の最後に透明を足す。
fn reduce_colors(image: &RgbaImage, max: usize, dither: bool) -> (Vec<[u8; 4]>, Vec<u8>) {
    let solid: Vec<u8> = image
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] != 0)
        .flatten()
        .copied()
        .collect();
    let every = (solid.len() / 4 / SAMPLES).clamp(1, 30) as i32;
    let quant = NeuQuant::new(every, max, &solid);
    drop(solid);
    let map = quant.color_map_rgb();
    let mut palette: Vec<[u8; 4]> = map
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[r, g, b]| [r, g, b, 255])
        .collect();
    let clear = palette.len();
    let nearest = |c: [u8; 3]| quant.index_of(&[c[0], c[1], c[2], 255]);

    let width = image.width() as usize;
    let mut indices = vec![0; width * image.height() as usize];
    // 次の画素に渡す誤差（16 倍の値。両端に1つずつ余分に持つ）。
    let mut errors = [vec![[0i32; 3]; width + 2], vec![[0i32; 3]; width + 2]];
    let mut has_clear = false;
    for (y, (row, out)) in image
        .as_raw()
        .chunks_exact(width * 4)
        .zip(indices.chunks_exact_mut(width))
        .enumerate()
    {
        let row = row.as_chunks::<4>().0;
        errors.swap(0, 1);
        let [this, next] = &mut errors;
        next.fill([0; 3]);
        // 縞ができないよう、1行ごとに向きを変える。
        let forward = y % 2 == 0;
        for i in 0..width {
            let x = if forward { i } else { width - 1 - i };
            let p = row[x];
            if p[3] == 0 {
                out[x] = clear as u8;
                has_clear = true;
                continue;
            }
            let mut want = [p[0], p[1], p[2]];
            if dither {
                for (c, e) in want.iter_mut().zip(this[x + 1]) {
                    *c = (i32::from(*c) + (e + 8).div_euclid(16)).clamp(0, 255) as u8;
                }
            }
            let index = nearest(want);
            out[x] = index as u8;
            if !dither {
                continue;
            }
            let (ahead, behind) = if forward { (x + 2, x) } else { (x, x + 2) };
            for c in 0..3 {
                let e = i32::from(want[c]) - i32::from(palette[index][c]);
                this[ahead][c] += e * 7;
                next[behind][c] += e * 3;
                next[x + 1][c] += e * 5;
                next[ahead][c] += e;
            }
        }
    }
    if has_clear {
        palette.push([0; 4]);
    }
    (palette, indices)
}
