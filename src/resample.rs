//! 拡大縮小エンジン（シート No.29〜32・No.211・No.212）。
//!
//! 7方式：Simple / Linear / Integra / Mitchell / Catmull-Rom / Lanczos3 / Magic Kernel Sharp。
//! 縦と横を別々に計算する（分離型のフィルター）。アルファは乗算済みにしてから計算し、
//! 透明な部分の色がにじまないようにする。「リニア光」をオンにすると、sRGBを明るさに比例する値に
//! 戻してから計算する。出力の一部（表示している範囲）だけを計算することもできる。

use std::sync::OnceLock;

use image::RgbaImage;
use serde::{Deserialize, Serialize};

/// 拡大縮小の方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Method {
    /// 最も近い画素（ドット絵・画素の確認向け）。
    Simple,
    /// 双線形（軽い）。50%未満の縮小では Integra に切り替える。
    Linear,
    /// 面積平均（大きな縮小向け）。
    Integra,
    /// Mitchell–Netravali（B = C = 1/3）。
    Mitchell,
    /// Catmull-Rom（Keys のキュービック a = -0.5。MassiGra の Cubic-0.5 と同じ）。
    CatmullRom,
    Lanczos3,
    /// Magic Kernel Sharp（2013年版）。
    MagicKernelSharp,
}

impl Method {
    pub const ALL: [Method; 7] = [
        Method::Simple,
        Method::Linear,
        Method::Integra,
        Method::Mitchell,
        Method::CatmullRom,
        Method::Lanczos3,
        Method::MagicKernelSharp,
    ];

    /// 画面に出す名前（方式の名前なので翻訳しない）。
    pub fn label(self) -> &'static str {
        match self {
            Method::Simple => "Simple",
            Method::Linear => "Linear",
            Method::Integra => "Integra",
            Method::Mitchell => "Mitchell",
            Method::CatmullRom => "Catmull-Rom",
            Method::Lanczos3 => "Lanczos3",
            Method::MagicKernelSharp => "Magic Kernel Sharp",
        }
    }

    /// 倍率に応じて、実際に使う方式（MassiGra の規則を受け継ぐ）。
    /// - Linear は 50% 未満の縮小で Integra に切り替える（No.31）
    /// - 高画質の方式は 1/100 未満の縮小で Integra に切り替える（No.32）
    pub fn effective(self, scale: f64) -> Method {
        match self {
            Method::Linear if scale < 0.5 => Method::Integra,
            Method::Mitchell | Method::CatmullRom | Method::Lanczos3 | Method::MagicKernelSharp
                if scale < 0.01 =>
            {
                Method::Integra
            }
            m => m,
        }
    }

    /// フィルターの広がり（元の画素で数えた半径。縮小のときは倍率で広げる）。
    fn support(self) -> f64 {
        match self {
            Method::Simple => 0.5,
            Method::Linear => 1.0,
            Method::Integra => 0.5,
            Method::Mitchell | Method::CatmullRom => 2.0,
            Method::Lanczos3 => 3.0,
            Method::MagicKernelSharp => 2.5,
        }
    }

    fn kernel(self, x: f64) -> f64 {
        let x = x.abs();
        match self {
            Method::Simple | Method::Integra => {
                if x < 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            Method::Linear => (1.0 - x).max(0.0),
            Method::Mitchell => cubic_bc(x, 1.0 / 3.0, 1.0 / 3.0),
            Method::CatmullRom => cubic_bc(x, 0.0, 0.5),
            Method::Lanczos3 => {
                if x < 1e-9 {
                    1.0
                } else if x < 3.0 {
                    let px = std::f64::consts::PI * x;
                    3.0 * px.sin() * (px / 3.0).sin() / (px * px)
                } else {
                    0.0
                }
            }
            // John Costella による Magic Kernel Sharp 2013 の式。
            Method::MagicKernelSharp => {
                if x <= 0.5 {
                    17.0 / 16.0 - 7.0 / 4.0 * x * x
                } else if x <= 1.5 {
                    (1.0 - x) * (7.0 / 4.0 - x)
                } else if x <= 2.5 {
                    -(2.5 - x) * (2.5 - x) / 8.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// Mitchell–Netravali の (B, C) 族のキュービック。
fn cubic_bc(x: f64, b: f64, c: f64) -> f64 {
    if x < 1.0 {
        ((12.0 - 9.0 * b - 6.0 * c) * x * x * x
            + (-18.0 + 12.0 * b + 6.0 * c) * x * x
            + (6.0 - 2.0 * b))
            / 6.0
    } else if x < 2.0 {
        ((-b - 6.0 * c) * x * x * x
            + (6.0 * b + 30.0 * c) * x * x
            + (-12.0 * b - 48.0 * c) * x
            + (8.0 * b + 24.0 * c))
            / 6.0
    } else {
        0.0
    }
}

/// 1本の出力画素に寄与する元の画素と、その重み。
#[derive(Debug, Clone, PartialEq)]
struct Contribution {
    start: usize,
    weights: Vec<f32>,
}

/// 1次元の重みの表を作る。`out_start..out_start+out_len` の出力画素の分だけ。
fn contributions(
    src_len: usize,
    dst_len: usize,
    out_start: usize,
    out_len: usize,
    method: Method,
) -> Vec<Contribution> {
    let scale = dst_len as f64 / src_len as f64;
    (out_start..out_start + out_len)
        .map(|i| {
            if method == Method::Integra {
                return area_contribution(src_len, scale, i);
            }
            // 出力画素の中心を、元の画像の座標に直す。
            let center = (i as f64 + 0.5) / scale;
            if method == Method::Simple {
                let j = (center.floor() as usize).min(src_len - 1);
                return Contribution {
                    start: j,
                    weights: vec![1.0],
                };
            }
            // 縮小のときはフィルターを広げて、元の画素を平均する。
            let stretch = (1.0 / scale).max(1.0);
            let support = method.support() * stretch;
            let lo = ((center - support).floor().max(0.0)) as usize;
            let hi = ((center + support).ceil() as usize).min(src_len);
            let mut w: Vec<f64> = (lo..hi)
                .map(|j| method.kernel((j as f64 + 0.5 - center) / stretch))
                .collect();
            normalize(&mut w, lo, center, src_len);
            trim(lo, w)
        })
        .collect()
}

/// 面積平均：出力画素が覆う元の範囲と、各画素が重なる長さを重みにする。
fn area_contribution(src_len: usize, scale: f64, i: usize) -> Contribution {
    let a = i as f64 / scale;
    let b = ((i + 1) as f64 / scale).min(src_len as f64);
    let lo = (a.floor() as usize).min(src_len - 1);
    let hi = (b.ceil() as usize).clamp(lo + 1, src_len);
    let mut w: Vec<f64> = (lo..hi)
        .map(|j| (b.min(j as f64 + 1.0) - a.max(j as f64)).max(0.0))
        .collect();
    let sum: f64 = w.iter().sum();
    if sum > 0.0 {
        w.iter_mut().for_each(|x| *x /= sum);
    } else {
        w = vec![1.0];
    }
    trim(lo, w)
}

fn normalize(w: &mut [f64], lo: usize, center: f64, src_len: usize) {
    let sum: f64 = w.iter().sum();
    if sum.abs() > 1e-12 {
        w.iter_mut().for_each(|x| *x /= sum);
    } else {
        // 重みが打ち消し合ったときは、最も近い画素を使う。
        let j = (center.floor() as usize).min(src_len - 1);
        w.iter_mut().for_each(|x| *x = 0.0);
        if let Some(x) = w.get_mut(j - lo) {
            *x = 1.0;
        }
    }
}

/// 両端の重み 0 を落とす。
fn trim(mut start: usize, w: Vec<f64>) -> Contribution {
    let first = w.iter().position(|&x| x != 0.0).unwrap_or(0);
    let last = w.iter().rposition(|&x| x != 0.0).unwrap_or(0);
    start += first;
    Contribution {
        start,
        weights: w[first..=last.max(first)]
            .iter()
            .map(|&x| x as f32)
            .collect(),
    }
}

/// sRGB（0〜255）を明るさに比例する値（0〜1）に直す表。
fn srgb_to_linear_table() -> &'static [f32; 256] {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0f32; 256];
        for (i, v) in t.iter_mut().enumerate() {
            let c = i as f64 / 255.0;
            *v = if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            } as f32;
        }
        t
    })
}

fn linear_to_srgb(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// 出力のうち計算する範囲。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    pub fn full(width: u32, height: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
        }
    }
}

/// 拡大縮小の条件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Params {
    /// 出力全体の大きさ。
    pub dst_width: u32,
    pub dst_height: u32,
    /// そのうち計算する範囲。
    pub region: Region,
    pub method: Method,
    pub linear_light: bool,
}

/// 画像を拡大縮小する。`params.region` の範囲だけを返す。
pub fn resize(src: &RgbaImage, params: &Params) -> RgbaImage {
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let (dw, dh) = (params.dst_width as usize, params.dst_height as usize);
    let r = params.region;
    let (rw, rh) = (r.width as usize, r.height as usize);
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || rw == 0 || rh == 0 {
        return RgbaImage::new(r.width, r.height);
    }
    // 等倍なら、その範囲をそのまま写す。
    if (sw, sh) == (dw, dh) {
        return image::imageops::crop_imm(src, r.x, r.y, r.width, r.height).to_image();
    }
    let mx = params.method.effective(dw as f64 / sw as f64);
    let my = params.method.effective(dh as f64 / sh as f64);
    let cols = contributions(sw, dw, r.x as usize, rw, mx);
    let rows = contributions(sh, dh, r.y as usize, rh, my);

    // 縦の計算で使う元の行だけを、横に計算しておく。
    let row_lo = rows.iter().map(|c| c.start).min().unwrap_or(0);
    let row_hi = rows
        .iter()
        .map(|c| c.start + c.weights.len())
        .max()
        .unwrap_or(0);
    let linear = params.linear_light;
    let plain: [f32; 256] = std::array::from_fn(|i| i as f32 / 255.0);
    let table = if linear {
        srgb_to_linear_table()
    } else {
        &plain
    };
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 16);

    // 横の計算：元の行 → 出力の幅。値は乗算済みアルファの f32（RGBA）。
    let mid_rows = row_hi - row_lo;
    let mut mid = vec![0f32; mid_rows * rw * 4];
    let chunk_rows = mid_rows.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (ci, chunk) in mid.chunks_mut(chunk_rows * rw * 4).enumerate() {
            let cols = &cols;
            s.spawn(move || {
                // 1行ぶんを乗算済みアルファの f32 に直してから、重みを掛けて足す。
                let mut line = vec![[0f32; 4]; sw];
                for (k, out_row) in chunk.chunks_mut(rw * 4).enumerate() {
                    let y = row_lo + ci * chunk_rows + k;
                    let src_row = &src.as_raw()[y * sw * 4..(y + 1) * sw * 4];
                    for (v, p) in line.iter_mut().zip(src_row.as_chunks::<4>().0) {
                        let a = p[3] as f32 / 255.0;
                        *v = [
                            table[p[0] as usize] * a,
                            table[p[1] as usize] * a,
                            table[p[2] as usize] * a,
                            a,
                        ];
                    }
                    for (o, c) in out_row.as_chunks_mut::<4>().0.iter_mut().zip(cols) {
                        let mut acc = [0f32; 4];
                        for (&w, p) in c.weights.iter().zip(&line[c.start..]) {
                            for ch in 0..4 {
                                acc[ch] += w * p[ch];
                            }
                        }
                        *o = acc;
                    }
                }
            });
        }
    });

    // 縦の計算：中間の行 → 出力の高さ。乗算済みアルファを戻して u8 にする。
    let mut out = vec![0u8; rw * rh * 4];
    let chunk_rows = rh.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (ci, chunk) in out.chunks_mut(chunk_rows * rw * 4).enumerate() {
            let rows = &rows;
            let mid = &mid;
            s.spawn(move || {
                let mut acc = vec![0f32; rw * 4];
                for (k, out_row) in chunk.chunks_mut(rw * 4).enumerate() {
                    let c = &rows[ci * chunk_rows + k];
                    // 行ごとに足していく（メモリを順に読むので速い）。
                    acc.fill(0.0);
                    for (t, &w) in c.weights.iter().enumerate() {
                        let m = &mid[(c.start + t - row_lo) * rw * 4..][..rw * 4];
                        for (a, &v) in acc.iter_mut().zip(m) {
                            *a += w * v;
                        }
                    }
                    for (px, acc) in out_row
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(acc.as_chunks::<4>().0)
                    {
                        let a = acc[3].clamp(0.0, 1.0);
                        if a <= 1e-6 {
                            *px = [0, 0, 0, 0];
                            continue;
                        }
                        for ch in 0..3 {
                            let v = (acc[ch] / a).clamp(0.0, 1.0);
                            let v = if linear { linear_to_srgb(v) } else { v };
                            px[ch] = (v * 255.0 + 0.5) as u8;
                        }
                        px[3] = (a * 255.0 + 0.5) as u8;
                    }
                }
            });
        }
    });
    RgbaImage::from_raw(r.width, r.height, out).expect("size matches")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn gradient(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            Rgba([
                (x * 255 / w.max(1)) as u8,
                (y * 255 / h.max(1)) as u8,
                100,
                255,
            ])
        })
    }

    fn params(w: u32, h: u32, method: Method, linear: bool) -> Params {
        Params {
            dst_width: w,
            dst_height: h,
            region: Region::full(w, h),
            method,
            linear_light: linear,
        }
    }

    #[test]
    fn weights_sum_to_one() {
        for m in Method::ALL {
            for (src, dst) in [(100, 37), (37, 100), (10, 10), (1000, 3), (3, 1000)] {
                for c in contributions(src, dst, 0, dst, m.effective(dst as f64 / src as f64)) {
                    let s: f32 = c.weights.iter().sum();
                    assert!((s - 1.0).abs() < 1e-4, "{m:?} {src}->{dst}: {s}");
                    assert!(c.start + c.weights.len() <= src);
                }
            }
        }
    }

    #[test]
    fn same_size_is_identity_for_interpolating_kernels() {
        // Mitchell と Magic Kernel Sharp は補間型ではない（等倍でも少しぼかす・締める）ので除く。
        let img = gradient(17, 9);
        for m in [
            Method::Simple,
            Method::Linear,
            Method::Integra,
            Method::CatmullRom,
            Method::Lanczos3,
        ] {
            let out = resize(&img, &params(17, 9, m, false));
            assert_eq!(out, img, "{m:?}");
        }
    }

    #[test]
    fn constant_image_stays_constant() {
        let img = RgbaImage::from_pixel(31, 23, Rgba([200, 50, 10, 255]));
        for m in Method::ALL {
            for linear in [false, true] {
                for (w, h) in [(10, 7), (90, 70)] {
                    let out = resize(&img, &params(w, h, m, linear));
                    for p in out.pixels() {
                        for c in 0..4 {
                            assert!(
                                (p[c] as i32 - img.get_pixel(0, 0)[c] as i32).abs() <= 1,
                                "{m:?} linear={linear} {p:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn transparent_color_does_not_bleed() {
        // 左が不透明の赤、右が透明の緑。透明部分の緑が混ざらないこと。
        let img = RgbaImage::from_fn(8, 2, |x, _| {
            if x < 4 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 255, 0, 0])
            }
        });
        for m in Method::ALL {
            let out = resize(&img, &params(3, 1, m, false));
            for p in out.pixels().filter(|p| p[3] > 10) {
                assert!(p[1] < 5, "{m:?} {p:?}");
            }
        }
    }

    #[test]
    fn linear_light_is_brighter_on_fine_lines() {
        // 白黒の縞を半分に縮めると、リニア光のほうが明るい（sRGB の平均だと暗く潰れる）。
        let img = RgbaImage::from_fn(64, 2, |x, _| {
            let v = if x % 2 == 0 { 255 } else { 0 };
            Rgba([v, v, v, 255])
        });
        let srgb = resize(&img, &params(32, 1, Method::Integra, false));
        let lin = resize(&img, &params(32, 1, Method::Integra, true));
        assert!((srgb.get_pixel(5, 0)[0] as i32 - 128).abs() <= 1);
        assert!((lin.get_pixel(5, 0)[0] as i32 - 188).abs() <= 1);
    }

    #[test]
    fn region_matches_crop_of_full() {
        let img = gradient(50, 40);
        for m in [Method::Lanczos3, Method::Integra, Method::Simple] {
            let full = resize(&img, &params(120, 90, m, false));
            let region = Region {
                x: 30,
                y: 20,
                width: 40,
                height: 25,
            };
            let part = resize(
                &img,
                &Params {
                    region,
                    ..params(120, 90, m, false)
                },
            );
            let crop = image::imageops::crop_imm(&full, 30, 20, 40, 25).to_image();
            assert_eq!(part, crop, "{m:?}");
        }
    }

    #[test]
    fn effective_method_rules() {
        assert_eq!(Method::Linear.effective(0.6), Method::Linear);
        assert_eq!(Method::Linear.effective(0.49), Method::Integra);
        assert_eq!(Method::Lanczos3.effective(0.02), Method::Lanczos3);
        assert_eq!(Method::Lanczos3.effective(0.009), Method::Integra);
        assert_eq!(Method::Simple.effective(0.001), Method::Simple);
    }

    #[test]
    fn magic_kernel_sharp_sums_to_one_on_integers() {
        let k = |x: f64| Method::MagicKernelSharp.kernel(x);
        let s: f64 = (-3..=3).map(|i| k(i as f64)).sum();
        assert!((s - 1.0).abs() < 1e-12);
        // 境目でつながっている。
        for b in [0.5, 1.5, 2.5] {
            assert!((k(b - 1e-9) - k(b + 1e-9)).abs() < 1e-6);
        }
    }

    #[test]
    fn simple_enlarge_repeats_pixels() {
        let img = RgbaImage::from_fn(2, 1, |x, _| Rgba([x as u8 * 255, 0, 0, 255]));
        let out = resize(&img, &params(6, 1, Method::Simple, false));
        let reds: Vec<u8> = out.pixels().map(|p| p[0]).collect();
        assert_eq!(reds, [0, 0, 0, 255, 255, 255]);
    }
}
