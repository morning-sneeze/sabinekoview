//! ぼかしと輪郭の強調（シート No.69〜No.72、No.119）。色の値（sRGB）のまま計算し、透明な部分の色はにじませない。

use image::{RgbaImage, imageops};

use crate::resample::{self, Method, Params, Region, max_threads};

/// これより強いぼかしは、縮めてからぼかして、元の大きさに戻す（見た目は変わらず、ずっと速い）。
const DIRECT_SIGMA: f32 = 4.0;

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
#[inline(always)]
fn premultiplied(p: &[u8; 4]) -> [f32; 4] {
    let a = f32::from(p[3]);
    let c = |i: usize| f32::from(p[i]) * a / 255.0;
    [c(0), c(1), c(2), a]
}

/// 不透明度を掛けた色を、元に戻す。
#[inline(always)]
fn straight(p: [f32; 4]) -> [f32; 4] {
    // すっかり透明なら、0 で割らないよう、0 倍する。
    let by = if p[3] > 0.0 { 255.0 / p[3] } else { 0.0 };
    [p[0] * by, p[1] * by, p[2] * by, p[3]]
}

/// 四捨五入する（範囲の外は、`as` が端の値にする）。
#[inline(always)]
fn to_u8(v: f32) -> u8 {
    (v + 0.5) as u8
}

/// ぼかしたものから、何を作るか。
#[derive(Clone, Copy)]
pub enum Finish {
    /// ぼかす。`keep` は元の画像を残す割合（0〜1）。
    Blur { keep: f32 },
    /// 輪郭を強調する。`amount` は強さ（1 で 100%）。ぼかしたものとの差が `threshold` より小さい所は
    /// 変えない。
    Sharpen { amount: f32, threshold: f32 },
}

/// ぼかしと輪郭の強調。画像の一部ずつ計算でき、どう分けても結果は変わらない。
pub struct Filter {
    finish: Finish,
    /// 真ん中から外への重み。強いぼかしでは使わない。
    weights: Vec<f32>,
    strong: Option<Strong>,
}

/// 縮めてからぼかしたもの。
struct Strong {
    small: RgbaImage,
    /// 計算に使った範囲。
    from: Region,
}

impl Filter {
    /// `sigma` は強さ（標準偏差。画素）。`area` は加工する範囲（強いぼかしでは、その周りだけを使う）。
    /// 何も変わらなければ None。
    pub fn new(src: &RgbaImage, area: Region, sigma: f32, finish: Finish) -> Option<Self> {
        let nothing = match finish {
            Finish::Blur { keep } => keep >= 1.0,
            Finish::Sharpen { amount, .. } => amount <= 0.0,
        };
        if nothing || sigma <= 0.0 || area.width == 0 || area.height == 0 {
            return None;
        }
        let is_strong = sigma > DIRECT_SIGMA;
        Some(Self {
            finish,
            weights: if is_strong { Vec::new() } else { kernel(sigma) },
            strong: is_strong.then(|| Strong::new(src, area, sigma)),
        })
    }

    /// `region` の所を計算して、`out` に書く。`stride` は、`out` の1行の長さ。このスレッドだけで行う。
    pub fn rows(&self, src: &RgbaImage, region: Region, out: &mut [u8], stride: usize) {
        let row = region.width as usize * 4;
        let line = src.width() as usize * 4;
        let from = |y: usize| {
            let start = (region.y as usize + y) * line + region.x as usize * 4;
            &src.as_raw()[start..start + row]
        };
        let out = out.chunks_mut(stride).take(region.height as usize);
        if let Some(strong) = &self.strong {
            let soft = strong.part(region);
            let rows = soft.as_raw().chunks_exact(row);
            let mut wide = vec![[0f32; 4]; region.width as usize];
            for (y, (soft, out)) in rows.zip(out).enumerate() {
                fast(
                    #[inline(always)]
                    || {
                        for (to, p) in wide.iter_mut().zip(soft.as_chunks::<4>().0) {
                            *to = premultiplied(p);
                        }
                        self.finish.row(from(y), &wide, &mut out[..row]);
                    },
                );
            }
            return;
        }
        let radius = self.weights.len() - 1;
        let bottom = src.height() as usize - 1;
        // 横にぼかした行を、次の行でも使えるように覚えておく（行の番号を余りで並べる）。
        let keep = radius * 2 + 1;
        let mut across = vec![0f32; keep * row];
        let mut kept = vec![usize::MAX; keep];
        let mut wide = vec![[0f32; 4]; region.width as usize + radius * 2];
        let mut sum = vec![[0f32; 4]; region.width as usize];
        for (i, out) in out.enumerate() {
            let y = region.y as usize + i;
            let rows = y.saturating_sub(radius)..=(y + radius).min(bottom);
            for y in rows.filter(|y| kept[y % keep] != *y).collect::<Vec<_>>() {
                kept[y % keep] = y;
                let to = &mut across[(y % keep) * row..][..row];
                let line = &src.as_raw()[y * line..][..line];
                fast(
                    #[inline(always)]
                    || self.across(line, region.x as usize, &mut wide, to),
                );
            }
            let row_at = |y: usize| &across[(y % keep) * row..][..row];
            fast(
                #[inline(always)]
                || {
                    let flat = sum.as_flattened_mut();
                    gather(flat, &self.weights, |i| {
                        (row_at(y.saturating_sub(i)), row_at((y + i).min(bottom)))
                    });
                    self.finish.row(from(i), &sum, &mut out[..row]);
                },
            );
        }
    }

    /// 元の行 `line` の、`x` から先を横にぼかす。`wide` は、左右に広げた行を置く所。
    #[inline(always)]
    fn across(&self, line: &[u8], x: usize, wide: &mut [[f32; 4]], out: &mut [f32]) {
        let radius = self.weights.len() - 1;
        let pixels = line.as_chunks::<4>().0;
        // 端の画素を外まで続ける。
        let left = radius.saturating_sub(x);
        let start = x + left - radius;
        let inside = (pixels.len() - start).min(wide.len() - left);
        wide[..left].fill(premultiplied(&pixels[0]));
        wide[left + inside..].fill(premultiplied(&pixels[pixels.len() - 1]));
        for (to, p) in wide[left..][..inside].iter_mut().zip(&pixels[start..]) {
            *to = premultiplied(p);
        }
        let (wide, len) = (wide.as_flattened(), out.len());
        let at = |x: usize| &wide[x * 4..][..len];
        gather(out, &self.weights, |i| (at(radius - i), at(radius + i)));
    }

    /// 画像の全体に行う。
    pub fn run(&self, src: &RgbaImage) -> RgbaImage {
        let mut out = RgbaImage::new(src.width(), src.height());
        self.run_in(src, Region::full(src.width(), src.height()), &mut out);
        out
    }

    /// `src` の `region` の所を計算して、同じ大きさの `out` の同じ所に書く。
    pub fn run_in(&self, src: &RgbaImage, region: Region, out: &mut RgbaImage) {
        let stride = src.width() as usize * 4;
        let rows = region.height.div_ceil(max_threads() as u32).max(1);
        let top = region.y as usize * stride;
        let out: &mut [u8] = out;
        let lines = &mut out[top..top + region.height as usize * stride];
        for_rows(lines, rows as usize * stride, |i, out| {
            let y = i as u32 * rows;
            let part = Region {
                y: region.y + y,
                height: rows.min(region.height - y),
                ..region
            };
            self.rows(src, part, &mut out[region.x as usize * 4..], stride);
        });
    }
}

impl Strong {
    fn new(src: &RgbaImage, area: Region, sigma: f32) -> Self {
        let from = area.expanded((sigma * 3.0).ceil() as u32 + 1, src.dimensions());
        let part;
        let src = match from == Region::full(src.width(), src.height()) {
            true => src,
            false => {
                part = imageops::crop_imm(src, from.x, from.y, from.width, from.height).to_image();
                &part
            }
        };
        let by = (sigma / 5.0).floor().max(2.0);
        let shrink = |n: u32| ((n as f32 / by).round() as u32).max(1);
        let (width, height) = (shrink(from.width), shrink(from.height));
        let small = resample::resize(
            src,
            &Params {
                dst_width: width,
                dst_height: height,
                region: Region::full(width, height),
                method: Method::Integra,
                linear_light: false,
            },
        );
        // 縮めるだけでも少しぼけるので、その分を引く。
        let rest = (sigma * sigma - by * by / 12.0).sqrt() / by;
        Self {
            small: blur(&small, rest, 0.0),
            from,
        }
    }

    /// 元の大きさに戻したものの、`region` の所。
    fn part(&self, region: Region) -> RgbaImage {
        let params = Params {
            dst_width: self.from.width,
            dst_height: self.from.height,
            region: Region {
                x: region.x - self.from.x,
                y: region.y - self.from.y,
                ..region
            },
            method: Method::CatmullRom,
            linear_light: false,
        };
        resample::resize_on(1, &self.small, &params)
    }
}

impl Finish {
    /// 1行分を仕上げる。`soft` は、ぼかした画素（不透明度を掛けた色）。
    #[inline(always)]
    fn row(&self, from: &[u8], soft: &[[f32; 4]], out: &mut [u8]) {
        let (from, out) = (from.as_chunks::<4>().0, out.as_chunks_mut::<4>().0);
        let pixels = from.iter().zip(soft).zip(out);
        match *self {
            Finish::Blur { keep } => {
                for ((from, soft), out) in pixels {
                    let from = premultiplied(from);
                    let mix = |i: usize| soft[i] + (from[i] - soft[i]) * keep;
                    let p = straight([mix(0), mix(1), mix(2), mix(3)]);
                    *out = p.map(to_u8);
                }
            }
            Finish::Sharpen { amount, threshold } => {
                for ((from, soft), out) in pixels {
                    let soft = straight(*soft);
                    let clear = from[3] == 0;
                    for c in 0..3 {
                        let value = f32::from(from[c]);
                        let diff = value - soft[c];
                        let strength = if diff.abs() >= threshold { amount } else { 0.0 };
                        let strength = if clear { 0.0 } else { strength };
                        out[c] = to_u8(value + diff * strength);
                    }
                    out[3] = from[3];
                }
            }
        }
    }
}

/// 1度に足す幅（値の数）。`sum` の一部が CPU の一番近いキャッシュに収まるようにする。
const BLOCK: usize = 2048;

/// `pair` の返す2つの行（真ん中から `i` だけ前と後ろ）に、重みを付けて足したものを、`sum` に入れる。
fn gather<'a>(sum: &mut [f32], weights: &[f32], pair: impl Fn(usize) -> (&'a [f32], &'a [f32])) {
    for (block, sum) in sum.chunks_mut(BLOCK).enumerate() {
        let part = |row: &'a [f32]| &row[block * BLOCK..][..sum.len()];
        let pairs = |i: usize| {
            let (a, b) = pair(i);
            [part(a), part(b)]
        };
        let middle = pairs(0)[0];
        let rows: Vec<[&[f32]; 2]> = (1..weights.len()).map(pairs).collect();
        for (s, v) in sum.iter_mut().zip(middle) {
            *s = v * weights[0];
        }
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // SAFETY: 使う命令があることを、上で確かめた。
            unsafe { add_pairs_avx2(sum, &rows, &weights[1..]) };
            continue;
        }
        add_pairs(sum, &rows, &weights[1..]);
    }
}

#[inline(always)]
fn add_pairs(sum: &mut [f32], rows: &[[&[f32]; 2]], weights: &[f32]) {
    let n = sum.len();
    // 2組ずつまとめて、`sum` の読み書きを減らす。
    let (rows2, rest) = rows.as_chunks::<2>();
    let (weights2, rest_weights) = weights.as_chunks::<2>();
    for ([p, q], [w, x]) in rows2.iter().zip(weights2) {
        let (a, b, c, d) = (&p[0][..n], &p[1][..n], &q[0][..n], &q[1][..n]);
        for i in 0..n {
            sum[i] += (a[i] + b[i]) * w + (c[i] + d[i]) * x;
        }
    }
    for (p, w) in rest.iter().zip(rest_weights) {
        let (a, b) = (&p[0][..n], &p[1][..n]);
        for i in 0..n {
            sum[i] += (a[i] + b[i]) * w;
        }
    }
}

/// `add_pairs` を、AVX2 の命令を使って行う。結果は同じ。
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn add_pairs_avx2(sum: &mut [f32], rows: &[[&[f32]; 2]], weights: &[f32]) {
    add_pairs(sum, rows, weights);
}

/// 短いくり返しを、この CPU で使えるいちばん速い命令で行う。結果は、どの命令でも同じ。
#[inline(always)]
pub fn fast<R>(work: impl FnOnce() -> R) -> R {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: 使う命令があることを、上で確かめた。
        return unsafe { with_avx2(work) };
    }
    work()
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn with_avx2<R>(work: impl FnOnce() -> R) -> R {
    work()
}

/// 画像の全体をぼかす。
pub fn blur(src: &RgbaImage, sigma: f32, keep: f32) -> RgbaImage {
    whole(src, sigma, Finish::Blur { keep })
}

/// 画像の全体の輪郭を強調する。
pub fn sharpen(src: &RgbaImage, sigma: f32, amount: f32, threshold: f32) -> RgbaImage {
    whole(src, sigma, Finish::Sharpen { amount, threshold })
}

fn whole(src: &RgbaImage, sigma: f32, finish: Finish) -> RgbaImage {
    let area = Region::full(src.width(), src.height());
    match Filter::new(src, area, sigma, finish) {
        Some(filter) => filter.run(src),
        None => src.clone(),
    }
}

/// 時計回りに `degrees` 度回す。広がった所は `background` にする。
pub fn rotate(src: &RgbaImage, degrees: f64, background: [u8; 4]) -> RgbaImage {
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

    /// 縮めてからぼかしても、そのままぼかしたものと、見た目が変わらない。
    #[test]
    fn strong_blur_looks_the_same() {
        let noise = |x: u32, y: u32, k: u32| (x * 7919 + y * 104_729 + k * 31).wrapping_pow(2) >> 5;
        let img = RgbaImage::from_fn(300, 200, |x, y| {
            let edge = if (x / 40 + y / 25) % 2 == 0 { 0 } else { 255 };
            let c = |k| if x < 150 { noise(x, y, k) as u8 } else { edge };
            Rgba([c(0), c(1), c(2), 255])
        });
        let area = Region::full(300, 200);
        for sigma in [DIRECT_SIGMA, 5.0, 8.0] {
            let direct = Filter {
                finish: Finish::Blur { keep: 0.0 },
                weights: kernel(sigma),
                strong: None,
            };
            let strong = Filter {
                strong: Some(Strong::new(&img, area, sigma)),
                ..Filter::new(&img, area, 1.0, Finish::Blur { keep: 0.0 }).expect("blurs")
            };
            let (direct, strong) = (direct.run(&img), strong.run(&img));
            // 画像の端では、端の画素の続け方が少し違うので除く。
            for (x, y, p) in direct.enumerate_pixels() {
                let inside = (6..294).contains(&x) && (6..194).contains(&y);
                let diff = p[0].abs_diff(strong.get_pixel(x, y)[0]);
                assert!(!inside || diff <= 5, "{sigma} {x},{y}: {diff}");
            }
        }
    }
}
