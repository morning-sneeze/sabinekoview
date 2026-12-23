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

    /// 四方に `by` 画素広げた範囲。大きさ `size` の画像の中に収める。
    pub fn expanded(self, by: u32, size: (u32, u32)) -> Self {
        let (x, y) = (self.x.saturating_sub(by), self.y.saturating_sub(by));
        let right = (self.x + self.width).saturating_add(by).min(size.0);
        let bottom = (self.y + self.height).saturating_add(by).min(size.1);
        Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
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
    resize_on(max_threads(), src, params)
}

/// `threads` 個のスレッドで行う `resize`。
pub fn resize_on(threads: usize, src: &RgbaImage, params: &Params) -> RgbaImage {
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

    let linear = params.linear_light;
    let plain: [f32; 256] = std::array::from_fn(|i| i as f32 / 255.0);
    let source = if linear {
        Source::Premultiplied(src.as_raw(), srgb_to_linear_table())
    } else if is_opaque(src.as_raw(), threads) {
        Source::Plain(src.as_raw())
    } else {
        Source::Premultiplied(src.as_raw(), &plain)
    };

    let mut out = vec![0u8; rw * rh * 4];
    resize_parallel(&source, sw, &cols, &rows, linear, threads, &mut out);
    RgbaImage::from_raw(r.width, r.height, out).expect("size matches")
}

/// 出力の行 `rows` を、スレッドに分けて計算する。
fn resize_parallel(
    source: &Source,
    source_width: usize,
    cols: &[Contribution],
    rows: &[Contribution],
    linear: bool,
    threads: usize,
    out: &mut [u8],
) {
    if threads == 1 {
        resize_rows_best(source, source_width, cols, rows, linear, out);
        return;
    }
    let chunk = rows.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (out, rows) in out
            .chunks_mut(chunk * cols.len() * 4)
            .zip(rows.chunks(chunk))
        {
            s.spawn(move || resize_rows_best(source, source_width, cols, rows, linear, out));
        }
    });
}

/// `resize_rows` を、この CPU で使えるいちばん速い命令で行う。
fn resize_rows_best(
    source: &Source,
    source_width: usize,
    cols: &[Contribution],
    rows: &[Contribution],
    linear: bool,
    out: &mut [u8],
) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
        // SAFETY: 使う命令があることを、上で確かめた。
        unsafe { resize_rows_avx2(source, source_width, cols, rows, linear, out) };
        return;
    }
    resize_rows::<false>(source, source_width, cols, rows, linear, out);
}

/// `resize_parts` で、1度に用意する元の行の数の目安。
const PART_SOURCE_ROWS: f64 = 384.0;

/// 元の画素を、要る所だけ `part` に作らせながら拡大縮小する。元の画像の全体を持たずに済む。
/// 結果は、全体を作ってから `resize` したものと同じ。`size` は元の画像の大きさ、`opaque` は透明な画素が
/// 1つも無いか。`part` は、空の Vec に、その範囲の画素を入れるもの。
/// 別々のスレッドから呼ぶ。
pub fn resize_parts(
    size: (u32, u32),
    params: &Params,
    opaque: bool,
    part: impl Fn(Region, &mut Vec<u8>) + Sync,
) -> RgbaImage {
    let (sw, sh) = (size.0 as usize, size.1 as usize);
    let (dw, dh) = (params.dst_width as usize, params.dst_height as usize);
    let r = params.region;
    let (rw, rh) = (r.width as usize, r.height as usize);
    if [sw, sh, dw, dh, rw, rh].contains(&0) {
        return RgbaImage::new(r.width, r.height);
    }
    let same = (sw, sh) == (dw, dh);
    let scale = (dw as f64 / sw as f64, dh as f64 / sh as f64);
    let methods = (
        params.method.effective(scale.0),
        params.method.effective(scale.1),
    );
    let contributions = |src, dst, start: u32, len: usize, method| match same {
        // 等倍なら、そのまま写す。
        true => (start as usize..start as usize + len)
            .map(|start| Contribution {
                start,
                weights: vec![1.0],
            })
            .collect(),
        false => contributions(src, dst, start as usize, len, method),
    };
    let mut cols = contributions(sw, dw, r.x, rw, methods.0);
    let rows = contributions(sh, dh, r.y, rh, methods.1);
    let left = cols.iter().map(|c| c.start).min().unwrap_or(0);
    let right = cols.iter().map(|c| c.start + c.weights.len()).max();
    let width = right.unwrap_or(0) - left;
    for c in &mut cols {
        c.start -= left;
    }
    let linear = params.linear_light;
    let plain: [f32; 256] = std::array::from_fn(|i| i as f32 / 255.0);
    let threads = max_threads();
    // 小さく分けるほど、境目で二重に作る行が増える。
    let count = ((PART_SOURCE_ROWS * scale.1) as usize)
        .min(rh.div_ceil(threads * 2))
        .max(1);

    let mut out = vec![0u8; rw * rh * 4];
    let queue = std::sync::Mutex::new(rows.chunks(count).zip(out.chunks_mut(count * rw * 4)));
    let next = || queue.lock().expect("resize threads").next();
    let run = |rows: &[Contribution], raw: &mut Vec<u8>, out: &mut [u8]| {
        let top = rows.iter().map(|c| c.start).min().unwrap_or(0);
        let bottom = rows.iter().map(|c| c.start + c.weights.len()).max();
        raw.clear();
        let region = Region {
            x: left as u32,
            y: top as u32,
            width: width as u32,
            height: (bottom.unwrap_or(top) - top) as u32,
        };
        part(region, raw);
        if same {
            out.copy_from_slice(raw);
            return;
        }
        let rows: Vec<_> = rows
            .iter()
            .map(|c| Contribution {
                start: c.start - top,
                weights: c.weights.clone(),
            })
            .collect();
        let source = match (linear, opaque) {
            (true, _) => Source::Premultiplied(raw, srgb_to_linear_table()),
            (false, true) => Source::Plain(raw),
            (false, false) => Source::Premultiplied(raw, &plain),
        };
        resize_rows_best(&source, width, &cols, &rows, linear, out);
    };
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut raw = Vec::new();
                while let Some((rows, out)) = next() {
                    run(rows, &mut raw, out);
                }
            });
        }
    });
    RgbaImage::from_raw(r.width, r.height, out).expect("size matches")
}

/// 元の画像を上から帯に分けて受け取りながら、拡大縮小する。元の画像の全体を持たずに済む。
/// 結果は `resize` と同じ（透明な部分がある画像の、不透明な帯だけは、丸めが 1 段違うことがある）。
pub struct BandResizer {
    params: Params,
    source_width: usize,
    cols: Vec<Contribution>,
    rows: Vec<Contribution>,
    threads: usize,
    /// まだ使う元の行と、その最初の行の番号。
    band: Vec<u8>,
    band_start: usize,
    out: Vec<u8>,
    /// 次に計算する出力の行。
    next: usize,
}

impl BandResizer {
    /// `source` は元の画像の大きさ。等倍のときと、大きさが 0 のときは None（`resize` に任せる）。
    pub fn new(source: (u32, u32), params: Params) -> Option<Self> {
        let (sw, sh) = (source.0 as usize, source.1 as usize);
        let (dw, dh) = (params.dst_width as usize, params.dst_height as usize);
        let r = params.region;
        let (rw, rh) = (r.width as usize, r.height as usize);
        if [sw, sh, dw, dh, rw, rh].contains(&0) || (sw, sh) == (dw, dh) {
            return None;
        }
        let mx = params.method.effective(dw as f64 / sw as f64);
        let my = params.method.effective(dh as f64 / sh as f64);
        Some(Self {
            params,
            source_width: sw,
            cols: contributions(sw, dw, r.x as usize, rw, mx),
            rows: contributions(sh, dh, r.y as usize, rh, my),
            threads: max_threads(),
            band: Vec::new(),
            band_start: 0,
            out: vec![0; rw * rh * 4],
            next: 0,
        })
    }

    /// 続きの行を渡す。
    pub fn push(&mut self, rows: &RgbaImage) {
        self.band.extend_from_slice(rows.as_raw());
        let stride = self.source_width * 4;
        let end = self.band_start + self.band.len() / stride;
        // 必要な元の行がそろった、出力の行。
        let ready = self.rows[self.next..]
            .iter()
            .take_while(|c| c.start + c.weights.len() <= end)
            .count();
        if ready > 0 {
            let rows: Vec<_> = self.rows[self.next..][..ready]
                .iter()
                .map(|c| Contribution {
                    start: c.start - self.band_start,
                    weights: c.weights.clone(),
                })
                .collect();
            let plain: [f32; 256] = std::array::from_fn(|i| i as f32 / 255.0);
            let linear = self.params.linear_light;
            let source = if linear {
                Source::Premultiplied(&self.band, srgb_to_linear_table())
            } else if is_opaque(&self.band, 1) {
                Source::Plain(&self.band)
            } else {
                Source::Premultiplied(&self.band, &plain)
            };
            let out_stride = self.cols.len() * 4;
            let out = &mut self.out[self.next * out_stride..][..ready * out_stride];
            resize_parallel(
                &source,
                self.source_width,
                &self.cols,
                &rows,
                linear,
                self.threads,
                out,
            );
            self.next += ready;
        }
        // もう使わない行を捨てる。
        let keep_from = self.rows[self.next..].iter().map(|c| c.start).min();
        let drop_rows = keep_from.unwrap_or(end).min(end) - self.band_start;
        self.band.drain(..drop_rows * stride);
        self.band_start += drop_rows;
    }

    /// 全部の行を渡し終えたあとの結果。足りなければ None。
    pub fn finish(self) -> Option<RgbaImage> {
        let r = self.params.region;
        (self.next == self.rows.len())
            .then(|| RgbaImage::from_raw(r.width, r.height, self.out))
            .flatten()
    }
}

/// 計算に使うスレッドの数。
pub fn max_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(16)
}

/// 計算に使う元の画素の用意のしかた。
enum Source<'a> {
    /// 不透明で、ガンマのかかった値のまま計算する。元の値（0〜255）をそのまま使える。
    Plain(&'a [u8]),
    /// 乗算済みアルファの値（0〜1）に直してから使う。
    Premultiplied(&'a [u8], &'a [f32; 256]),
}

/// 透明な画素が1つも無いか。
fn is_opaque(raw: &[u8], threads: usize) -> bool {
    let alpha = u32::from_ne_bytes([0, 0, 0, 255]);
    let check = |part: &[u8]| {
        part.chunks(1 << 15).all(|block| {
            let pixels = block.as_chunks::<4>().0.iter();
            pixels.fold(u32::MAX, |a, p| a & u32::from_ne_bytes(*p)) & alpha == alpha
        })
    };
    if threads == 1 {
        return check(raw);
    }
    // はじめのほうに透明な画素があれば、スレッドを作るまでもない。
    let (head, rest) = raw.split_at(raw.len().min(1 << 20));
    if !check(head) {
        return false;
    }
    let size = rest.len().div_ceil(threads).next_multiple_of(4).max(4);
    std::thread::scope(|s| {
        let parts: Vec<_> = rest.chunks(size).map(|p| s.spawn(|| check(p))).collect();
        parts.into_iter().all(|p| p.join().unwrap_or(false))
    })
}

/// `a * b + c`。使える CPU では1つの命令で計算する。
#[inline(always)]
fn mul_add<const FMA: bool>(a: f32, b: f32, c: f32) -> f32 {
    if FMA { a.mul_add(b, c) } else { a * b + c }
}

/// 重みを付けた行を足す。`acc` に、`rows` の行（同じ長さ）を `weights` 倍して足し込む。
#[inline(always)]
fn add_rows<T: Copy, const FMA: bool>(
    acc: &mut [f32],
    rows: &[&[T]],
    weights: &[f32],
    value: impl Fn(T) -> f32 + Copy,
) {
    // 4行ずつまとめて、`acc` の読み書きを減らす。
    let (rows4, rest) = rows.as_chunks::<4>();
    let (weights4, rest_weights) = weights.as_chunks::<4>();
    for (r, w) in rows4.iter().zip(weights4) {
        let n = acc.len();
        let (a, b, c, d) = (&r[0][..n], &r[1][..n], &r[2][..n], &r[3][..n]);
        for i in 0..n {
            let mut v = mul_add::<FMA>(value(a[i]), w[0], acc[i]);
            v = mul_add::<FMA>(value(b[i]), w[1], v);
            v = mul_add::<FMA>(value(c[i]), w[2], v);
            acc[i] = mul_add::<FMA>(value(d[i]), w[3], v);
        }
    }
    for (r, &w) in rest.iter().zip(rest_weights) {
        for (o, &v) in acc.iter_mut().zip(*r) {
            *o = mul_add::<FMA>(value(v), w, *o);
        }
    }
}

/// 1度に縦に足す幅（値の数）。`acc` の一部が CPU の一番近いキャッシュに収まるようにする。
const BLOCK: usize = 4096;

/// 出力の行 `out`（`first` 行目から）を計算する。先に縦、次に横の順。
/// 途中の結果は1行分しか持たないので、メモリをほとんど使わない。
#[inline(always)]
fn resize_rows<const FMA: bool>(
    source: &Source,
    source_width: usize,
    cols: &[Contribution],
    rows: &[Contribution],
    linear: bool,
    out: &mut [u8],
) {
    // 横の計算で使う元の列だけを扱う。
    let col_lo = cols.iter().map(|c| c.start).min().unwrap_or(0);
    let col_hi = cols.iter().map(|c| c.start + c.weights.len()).max();
    let width = col_hi.unwrap_or(0) - col_lo;
    let stride = source_width * 4;
    let mut acc = vec![0f32; width * 4];

    // 乗算済みに直した行を、次の出力の行でも使えるように覚えておく（行の番号を余りで並べる）。
    let keep = match source {
        Source::Plain(_) => 0,
        Source::Premultiplied(..) => rows.iter().map(|c| c.weights.len()).max().unwrap_or(0),
    };
    let mut kept = vec![0f32; keep * width * 4];
    let mut kept_rows = vec![usize::MAX; keep];

    for (c, out_row) in rows.iter().zip(out.chunks_exact_mut(cols.len() * 4)) {
        let taps = c.start..c.start + c.weights.len();
        acc.fill(0.0);
        let scale = match source {
            Source::Plain(raw) => {
                let lines: Vec<&[u8]> = taps
                    .map(|y| &raw[y * stride + col_lo * 4..][..width * 4])
                    .collect();
                for (b, part) in acc.chunks_mut(BLOCK).enumerate() {
                    let at = b * BLOCK..b * BLOCK + part.len();
                    let parts: Vec<&[u8]> = lines.iter().map(|l| &l[at.clone()]).collect();
                    add_rows::<u8, FMA>(part, &parts, &c.weights, |v| v as f32);
                }
                255.0
            }
            Source::Premultiplied(raw, table) => {
                for y in taps.clone() {
                    if kept_rows[y % keep] == y {
                        continue;
                    }
                    kept_rows[y % keep] = y;
                    let line = &mut kept[(y % keep) * width * 4..][..width * 4];
                    let from = &raw[y * stride + col_lo * 4..][..width * 4];
                    let pairs = line.as_chunks_mut::<4>().0.iter_mut();
                    for (v, p) in pairs.zip(from.as_chunks::<4>().0) {
                        let a = p[3] as f32 / 255.0;
                        *v = [
                            table[p[0] as usize] * a,
                            table[p[1] as usize] * a,
                            table[p[2] as usize] * a,
                            a,
                        ];
                    }
                }
                let lines: Vec<&[f32]> = taps
                    .map(|y| &kept[(y % keep) * width * 4..][..width * 4])
                    .collect();
                add_rows::<f32, FMA>(&mut acc, &lines, &c.weights, |v| v);
                1.0
            }
        };

        let line = acc.as_chunks::<4>().0;
        for (px, c) in out_row.as_chunks_mut::<4>().0.iter_mut().zip(cols) {
            let mut v = [0f32; 4];
            for (&w, p) in c.weights.iter().zip(&line[c.start - col_lo..]) {
                for ch in 0..4 {
                    v[ch] = mul_add::<FMA>(p[ch], w, v[ch]);
                }
            }
            if scale == 255.0 {
                let byte = |v: f32| (v + 0.5) as u8;
                *px = [byte(v[0]), byte(v[1]), byte(v[2]), 255];
                continue;
            }
            // 乗算済みアルファを戻して u8 にする。
            let a = v[3].clamp(0.0, 1.0);
            if a <= 1e-6 {
                *px = [0, 0, 0, 0];
                continue;
            }
            for ch in 0..3 {
                let v = (v[ch] / a).clamp(0.0, 1.0);
                let v = if linear { linear_to_srgb(v) } else { v };
                px[ch] = (v * 255.0 + 0.5) as u8;
            }
            px[3] = (a * 255.0 + 0.5) as u8;
        }
    }
}

/// `resize_rows` を、AVX2 と FMA の命令を使って行う。
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn resize_rows_avx2(
    source: &Source,
    source_width: usize,
    cols: &[Contribution],
    rows: &[Contribution],
    linear: bool,
    out: &mut [u8],
) {
    resize_rows::<true>(source, source_width, cols, rows, linear, out);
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
    fn bands_give_the_same_result() {
        let noise =
            |x: u32, y: u32, k: u32| (x * 7919 + y * 104_729 + k * 31).wrapping_pow(2) as u8;
        let opaque = RgbaImage::from_fn(211, 307, |x, y| {
            Rgba([noise(x, y, 0), noise(x, y, 1), noise(x, y, 2), 255])
        });
        let mut clear = opaque.clone();
        for (x, y, p) in clear.enumerate_pixels_mut() {
            if y >= 100 {
                p[3] = noise(x, y, 3);
            }
        }
        for (img, tolerance) in [(&opaque, 0), (&clear, 1)] {
            for method in Method::ALL {
                for (w, h, linear) in [(97, 141, false), (60, 87, true), (300, 437, false)] {
                    let mut p = params(w, h, method, linear);
                    for region in [
                        p.region,
                        Region {
                            x: 11,
                            y: 31,
                            width: 40,
                            height: 30,
                        },
                    ] {
                        p.region = region;
                        let whole = resize(img, &p);
                        let mut r = BandResizer::new(img.dimensions(), p).unwrap();
                        for y in (0..307).step_by(32) {
                            let rows = (307 - y).min(32);
                            r.push(&image::imageops::crop_imm(img, 0, y, 211, rows).to_image());
                        }
                        let banded = r.finish().unwrap();
                        let diff = whole.iter().zip(banded.iter()).map(|(a, b)| a.abs_diff(*b));
                        assert!(diff.max() <= Some(tolerance), "{method:?} {w}x{h}");
                    }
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

    /// 式のとおりに、1画素ずつ計算したもの（`resize` を確かめるため）。
    fn reference(src: &RgbaImage, p: &Params) -> RgbaImage {
        let (sw, sh) = src.dimensions();
        let mx = p.method.effective(p.dst_width as f64 / sw as f64);
        let my = p.method.effective(p.dst_height as f64 / sh as f64);
        let r = p.region;
        let size = |v: u32| v as usize;
        let cols = contributions(size(sw), size(p.dst_width), size(r.x), size(r.width), mx);
        let rows = contributions(size(sh), size(p.dst_height), size(r.y), size(r.height), my);
        let table = srgb_to_linear_table();
        RgbaImage::from_fn(r.width, r.height, |x, y| {
            let (c, l) = (&cols[x as usize], &rows[y as usize]);
            let mut sum = [0f64; 4];
            for (j, wy) in l.weights.iter().enumerate() {
                for (i, wx) in c.weights.iter().enumerate() {
                    let p4 = src.get_pixel((c.start + i) as u32, (l.start + j) as u32).0;
                    let a = p4[3] as f64 / 255.0;
                    let w = *wx as f64 * *wy as f64;
                    for ch in 0..3 {
                        let v = if p.linear_light {
                            table[p4[ch] as usize] as f64
                        } else {
                            p4[ch] as f64 / 255.0
                        };
                        sum[ch] += v * a * w;
                    }
                    sum[3] += a * w;
                }
            }
            let a = sum[3].clamp(0.0, 1.0);
            if a <= 1e-6 {
                return Rgba([0; 4]);
            }
            let byte = |v: f64| {
                let v = (v / a).clamp(0.0, 1.0) as f32;
                let v = if p.linear_light { linear_to_srgb(v) } else { v };
                (v * 255.0 + 0.5) as u8
            };
            let alpha = (a * 255.0 + 0.5) as u8;
            Rgba([byte(sum[0]), byte(sum[1]), byte(sum[2]), alpha])
        })
    }

    #[test]
    fn result_follows_the_formula() {
        // 細かい模様と、なだらかな部分の両方を含む画像。
        let make = |alpha: bool| {
            let mut seed = 7u32;
            RgbaImage::from_fn(131, 83, |x, y| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let v = if x < 70 {
                    (seed >> 24) as u8
                } else {
                    (x + y) as u8
                };
                let a = if alpha { 55 + (x + y) as u8 % 200 } else { 255 };
                Rgba([v, v.wrapping_mul(3), 255 - v, a])
            })
        };
        for (alpha, linear) in [(false, false), (false, true), (true, false), (true, true)] {
            let img = make(alpha);
            for m in Method::ALL {
                for (w, h) in [(80, 53), (23, 15), (130, 82), (200, 127), (131, 40)] {
                    for region in [
                        Region::full(w, h),
                        Region {
                            x: w / 5,
                            y: h / 3,
                            width: w / 2,
                            height: h / 2,
                        },
                    ] {
                        let p = Params {
                            region,
                            ..params(w, h, m, linear)
                        };
                        let (a, b) = (resize(&img, &p), reference(&img, &p));
                        assert_eq!(a.dimensions(), b.dimensions());
                        let pairs = a.as_raw().iter().zip(b.as_raw());
                        let worst = pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                        let case = format!("{m:?} {w}x{h} alpha={alpha} linear={linear}");
                        assert!(worst <= 1, "{case} {region:?}: {worst}");
                    }
                }
            }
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
