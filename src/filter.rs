//! ぼかしと輪郭の強調（シート No.69〜No.72、No.119）。色の値（sRGB）のまま計算し、透明な部分の色はにじませない。

use image::RgbaImage;

use crate::resample::{self, Method, Params, Region, max_threads};

/// これより強いぼかしは、縮めてからぼかして、元の大きさに戻す（見た目は変わらず、ずっと速い）。
const DIRECT_SIGMA: f32 = 10.0;

/// 行ごとの仕事を、スレッドに分けて行う。`work` には、行の番号と、その行の出力を渡す。
pub fn for_rows<T: Send>(out: &mut [T], row_len: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    if out.is_empty() || row_len == 0 {
        return;
    }
    let rows = out.len() / row_len;
    let chunk = rows.div_ceil(max_threads()).max(1);
    let work = &work;
    std::thread::scope(|s| {
        for (i, part) in out.chunks_mut(chunk * row_len).enumerate() {
            s.spawn(move || {
                for (y, row) in part.chunks_mut(row_len).enumerate() {
                    work(i * chunk + y, row);
                }
            });
        }
    });
}

/// 正規分布の重み（真ん中から外へ。左右の合計が 1）。
fn kernel(sigma: f32) -> Vec<f32> {
    let radius = (sigma * 3.0).ceil().max(1.0) as usize;
    // 半径が小さいときに形が崩れないよう、画素の中心の値でなく、画素の幅での平均を使う。
    let weight = |i: usize| {
        const PARTS: usize = 8;
        let at = |k: usize| i as f32 - 0.5 + (k as f32 + 0.5) / PARTS as f32;
        (0..PARTS)
            .map(|k| (-at(k).powi(2) / (2.0 * sigma * sigma)).exp())
            .sum::<f32>()
    };
    let half: Vec<f32> = (0..=radius).map(weight).collect();
    let total = half[0] + 2.0 * half[1..].iter().sum::<f32>();
    half.iter().map(|w| w / total).collect()
}

/// 不透明度を掛けた色（0〜255）。
fn premultiplied(p: &[u8; 4]) -> [f32; 4] {
    let a = f32::from(p[3]);
    let c = |i: usize| f32::from(p[i]) * a / 255.0;
    [c(0), c(1), c(2), a]
}

/// 不透明度を掛けた色を、元に戻す。
fn straight(p: [f32; 4]) -> [f32; 4] {
    if p[3] <= 0.0 {
        return [0.0; 4];
    }
    let c = |v: f32| v * 255.0 / p[3];
    [c(p[0]), c(p[1]), c(p[2]), p[3]]
}

fn to_u8(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// ぼかした画素（不透明度を掛けた色）を1行ずつ作り、`emit`（元の行、ぼかした行、出力の行）で仕上げる。
fn blurred(
    src: &RgbaImage,
    sigma: f32,
    emit: impl Fn(&[u8], &[[f32; 4]], &mut [u8]) + Sync,
) -> RgbaImage {
    let (width, height) = (src.width() as usize, src.height() as usize);
    let mut out = RgbaImage::new(src.width(), src.height());
    if width == 0 || height == 0 {
        return out;
    }
    let source = |y: usize| &src.as_raw()[y * width * 4..(y + 1) * width * 4];
    if sigma > DIRECT_SIGMA {
        let small = blur_small(src, sigma);
        for_rows(&mut out, width * 4, |y, out| {
            let start = y * width * 4;
            let row = small.as_raw()[start..start + width * 4]
                .as_chunks::<4>()
                .0
                .iter();
            let row: Vec<[f32; 4]> = row.map(premultiplied).collect();
            emit(source(y), &row, out);
        });
        return out;
    }
    let weights = kernel(sigma);
    let radius = weights.len() - 1;
    // 横にぼかしたもの。小数の代わりに 256 倍の整数で持って、メモリを半分にする。
    let mut across = vec![[0u16; 4]; width * height];
    for_rows(&mut across, width, |y, out| {
        // 端の画素を外まで続ける。
        let row: Vec<[f32; 4]> = source(y)
            .as_chunks::<4>()
            .0
            .iter()
            .map(premultiplied)
            .collect();
        let mut wide = vec![row[0]; radius];
        wide.extend_from_slice(&row);
        wide.extend(std::iter::repeat_n(row[width - 1], radius));
        for (x, out) in out.iter_mut().enumerate() {
            let at = x + radius;
            let mut sum = wide[at].map(|v| v * weights[0]);
            for (i, w) in weights.iter().enumerate().skip(1) {
                let (a, b) = (wide[at - i], wide[at + i]);
                for c in 0..4 {
                    sum[c] += (a[c] + b[c]) * w;
                }
            }
            *out = sum.map(|v| (v * 256.0 + 0.5) as u16);
        }
    });
    for_rows(&mut out, width * 4, |y, out| {
        let mut sum = vec![[0f32; 4]; width];
        let mut add = |y: usize, w: f32| {
            let w = w / 256.0;
            for (s, p) in sum.iter_mut().zip(&across[y * width..(y + 1) * width]) {
                for c in 0..4 {
                    s[c] += f32::from(p[c]) * w;
                }
            }
        };
        add(y, weights[0]);
        for (i, w) in weights.iter().enumerate().skip(1) {
            add(y.saturating_sub(i), *w);
            add((y + i).min(height - 1), *w);
        }
        emit(source(y), &sum, out);
    });
    out
}

/// 縮めてぼかし、元の大きさに戻したもの。
fn blur_small(src: &RgbaImage, sigma: f32) -> RgbaImage {
    let (width, height) = src.dimensions();
    let by = (sigma / 5.0).floor().max(2.0);
    let shrink = |n: u32| ((n as f32 / by).round() as u32).max(1);
    let resize = |img: &RgbaImage, width: u32, height: u32, method: Method| {
        let params = Params {
            dst_width: width,
            dst_height: height,
            region: Region::full(width, height),
            method,
            linear_light: false,
        };
        resample::resize(img, &params)
    };
    let small = resize(src, shrink(width), shrink(height), Method::Integra);
    // 縮めるだけでも少しぼけるので、その分を引く。
    let rest = (sigma * sigma - by * by / 12.0).sqrt() / by;
    let small = blur(&small, rest, 0.0);
    resize(&small, width, height, Method::CatmullRom)
}

/// ぼかす。`sigma` は強さ（標準偏差。画素）、`keep` は元の画像を残す割合（0〜1）。
pub fn blur(src: &RgbaImage, sigma: f32, keep: f32) -> RgbaImage {
    if sigma <= 0.0 || keep >= 1.0 {
        return src.clone();
    }
    blurred(src, sigma, |from, soft, out| {
        let (from, out) = (from.as_chunks::<4>().0, out.as_chunks_mut::<4>().0);
        for ((from, soft), out) in from.iter().zip(soft).zip(out) {
            let from = premultiplied(from);
            let mix = |i: usize| soft[i] + (from[i] - soft[i]) * keep;
            let p = straight([mix(0), mix(1), mix(2), mix(3)]);
            *out = p.map(to_u8);
        }
    })
}

/// 輪郭を強調する。`amount` は強さ（1 で 100%）。ぼかしたものとの差が `threshold` より小さい所は変えない。
pub fn sharpen(src: &RgbaImage, sigma: f32, amount: f32, threshold: f32) -> RgbaImage {
    if sigma <= 0.0 || amount <= 0.0 {
        return src.clone();
    }
    blurred(src, sigma, |from, soft, out| {
        let (from, out) = (from.as_chunks::<4>().0, out.as_chunks_mut::<4>().0);
        for ((from, soft), out) in from.iter().zip(soft).zip(out) {
            out[3] = from[3];
            let soft = straight(*soft);
            for c in 0..3 {
                let value = f32::from(from[c]);
                let diff = value - soft[c];
                out[c] = match diff.abs() >= threshold && from[3] > 0 {
                    true => to_u8(value + diff * amount),
                    false => from[c],
                };
            }
        }
    })
}

/// 時計回りに `degrees` 度回す。広がった所は `background` にする。
pub fn rotate(src: &RgbaImage, degrees: f64, background: [u8; 4]) -> RgbaImage {
    use image::imageops;
    let degrees = degrees.rem_euclid(360.0);
    match degrees {
        0.0 => return src.clone(),
        90.0 => return imageops::rotate90(src),
        180.0 => return imageops::rotate180(src),
        270.0 => return imageops::rotate270(src),
        _ => {}
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (w, h) = (f64::from(src.width()), f64::from(src.height()));
    // ごくわずかなはみ出しのために、1画素広げない。
    let side = |v: f64| ((v - 0.01).ceil() as u32).max(1);
    let width = side(w * cos.abs() + h * sin.abs());
    let height = side(w * sin.abs() + h * cos.abs());
    let ground = premultiplied(&background);
    let (sw, sh) = (i64::from(src.width()), i64::from(src.height()));
    let pixels = src.as_raw().as_chunks::<4>().0;
    let pixel = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= sw || y >= sh {
            return ground;
        }
        premultiplied(&pixels[(y * sw + x) as usize])
    };
    // Catmull-Rom の、4つの画素の重み。
    let weights = |t: f32| {
        let (t2, t3) = (t * t, t * t * t);
        [
            (-t3 + 2.0 * t2 - t) / 2.0,
            (3.0 * t3 - 5.0 * t2 + 2.0) / 2.0,
            (-3.0 * t3 + 4.0 * t2 + t) / 2.0,
            (t3 - t2) / 2.0,
        ]
    };
    let mut out = RgbaImage::new(width, height);
    let (cx, cy) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
    for_rows(&mut out, width as usize * 4, |y, out| {
        let dy = y as f64 + 0.5 - cy;
        for (x, out) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let dx = x as f64 + 0.5 - cx;
            let sx = dx * cos + dy * sin + w / 2.0 - 0.5;
            let sy = -dx * sin + dy * cos + h / 2.0 - 0.5;
            let (x0, y0) = (sx.floor(), sy.floor());
            let (wx, wy) = (weights((sx - x0) as f32), weights((sy - y0) as f32));
            let (x0, y0) = (x0 as i64, y0 as i64);
            if x0 < -2 || y0 < -2 || x0 > sw || y0 > sh {
                *out = background;
                continue;
            }
            let mut sum = [0f32; 4];
            for (j, wy) in wy.iter().enumerate() {
                for (i, wx) in wx.iter().enumerate() {
                    let p = pixel(x0 + i as i64 - 1, y0 + j as i64 - 1);
                    for c in 0..4 {
                        sum[c] += p[c] * wx * wy;
                    }
                }
            }
            sum[3] = sum[3].min(255.0);
            *out = straight(sum).map(to_u8);
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn step() -> RgbaImage {
        RgbaImage::from_fn(200, 60, |x, _| match x < 100 {
            true => Rgba([50, 50, 50, 255]),
            false => Rgba([200, 200, 200, 255]),
        })
    }

    #[test]
    fn blur_follows_the_normal_distribution() {
        for sigma in [0.8, 5.0, 9.9, 12.0, 20.0] {
            let out = blur(&step(), sigma, 0.0);
            assert_eq!(out.dimensions(), (200, 60));
            // 境目から標準偏差1つ分離れた所は、84.1% と 15.9%。
            let at = |d: f32| {
                let x = 99.5 + d;
                let (a, t) = (x.floor(), x - x.floor());
                let v = |x: f32| f32::from(out.get_pixel(x as u32, 30)[0]);
                (v(a) * (1.0 - t) + v(a + 1.0) * t - 50.0) / 150.0
            };
            let near = |v: f32, want: f32| (v - want).abs() < if sigma < 1.0 { 0.05 } else { 0.02 };
            assert!(near(at(0.0), 0.5), "{sigma}: {}", at(0.0));
            assert!(near(at(sigma), 0.841), "{sigma}: {}", at(sigma));
            assert!(near(at(-sigma), 0.159), "{sigma}: {}", at(-sigma));
        }
    }

    #[test]
    fn flat_images_do_not_change() {
        let flat = RgbaImage::from_pixel(70, 50, Rgba([13, 200, 77, 128]));
        for sigma in [0.4, 3.0, 30.0] {
            assert!(blur(&flat, sigma, 0.3) == flat, "{sigma}");
            assert!(sharpen(&flat, sigma, 2.0, 0.0) == flat, "{sigma}");
        }
        let one = RgbaImage::from_pixel(1, 1, Rgba([13, 200, 77, 255]));
        assert_eq!(blur(&one, 50.0, 0.0), one);
    }

    #[test]
    fn colors_under_transparent_pixels_do_not_spread() {
        let img = RgbaImage::from_fn(40, 9, |x, _| match x < 20 {
            true => Rgba([0, 0, 255, 255]),
            false => Rgba([255, 0, 0, 0]),
        });
        let out = blur(&img, 2.0, 0.0);
        assert!(
            out.pixels()
                .all(|p| p[0] == 0 && (p[3] == 0 || p[2] == 255))
        );
        assert!(
            (120..=135).contains(&out.get_pixel(20, 4)[3].max(out.get_pixel(19, 4)[3]))
                || out.get_pixel(20, 4)[3] > 90
        );
    }

    #[test]
    fn sharpening_raises_the_contrast_of_edges() {
        let out = sharpen(&step(), 1.0, 1.0, 0.0);
        let v = |x| out.get_pixel(x, 30)[0];
        assert!(v(99) < 50 && v(100) > 200);
        assert_eq!((v(50), v(150)), (50, 200));
        // 差がしきい値より小さければ、変えない。
        assert_eq!(sharpen(&step(), 1.0, 1.0, 100.0), step());
    }

    #[test]
    fn rotation_keeps_the_center_and_grows() {
        let img = RgbaImage::from_fn(41, 21, |x, y| match (x, y) {
            (18..=22, 8..=12) => Rgba([255, 0, 0, 255]),
            _ => Rgba([0, 0, 255, 255]),
        });
        assert_eq!(rotate(&img, 90.0, [0; 4]), image::imageops::rotate90(&img));
        assert_eq!(
            rotate(&img, -90.0, [0; 4]),
            image::imageops::rotate270(&img)
        );
        assert_eq!(rotate(&img, 360.0, [0; 4]), img);
        let out = rotate(&img, 30.0, [0; 4]);
        // 41×cos30°＋21×sin30° ＝ 46.0、41×sin30°＋21×cos30° ＝ 38.7
        assert_eq!(out.dimensions(), (46, 39));
        assert_eq!(out.get_pixel(23, 19).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(0, 0).0, [0; 4]);
        // 時計回り：右上のかどは、右の端に来る。
        let marked = RgbaImage::from_fn(40, 40, |x, y| match x > 30 && y < 10 {
            true => Rgba([255, 255, 255, 255]),
            false => Rgba([0, 0, 0, 255]),
        });
        let out = rotate(&marked, 45.0, [0, 0, 0, 255]);
        assert_eq!(out.get_pixel(out.width() - 8, out.height() / 2).0, [255; 4]);
    }
}
