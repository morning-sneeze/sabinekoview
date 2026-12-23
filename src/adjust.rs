//! 色の調整と、シャープ・ぼかし（シート No.64〜No.72）。ファイルの色の値のまま計算し、不透明度は変えない
//! （ぼかしは、不透明度もぼかす）。

use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::filter::{self, Filter, Finish, for_rows};
use crate::resample::{self, Params, Region};
use crate::select::Area;

/// 自動で調整するとき、暗い側と明るい側で無視する画素の割合（ごみのような点に引きずられないように）。
const AUTO_CLIP: f64 = 0.001;

/// ダイアログを出さずに行う調整。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    AutoContrast,
    AutoLevels,
    Invert,
    Gray,
    SharpenWeak,
    SharpenStrong,
    SharpenEdges,
    BlurWeak,
    BlurStrong,
    BlurSoft,
}

impl Preset {
    /// 翻訳ファイルの名前。
    pub const fn label(self) -> &'static str {
        match self {
            Preset::AutoContrast => "menu-image-auto-contrast",
            Preset::AutoLevels => "menu-image-auto-levels",
            Preset::Invert => "menu-image-invert",
            Preset::Gray => "menu-image-gray",
            Preset::SharpenWeak => "menu-image-sharpen-weak",
            Preset::SharpenStrong => "menu-image-sharpen-strong",
            Preset::SharpenEdges => "menu-image-sharpen-edges",
            Preset::BlurWeak => "menu-image-blur-weak",
            Preset::BlurStrong => "menu-image-blur-strong",
            Preset::BlurSoft => "menu-image-blur-soft",
        }
    }

    pub fn adjust(self) -> Adjust {
        let sharpen = |radius, amount, threshold| {
            Adjust::Sharpen(Sharpen {
                radius,
                amount,
                threshold,
            })
        };
        let blur = |radius, transparency| {
            Adjust::Blur(Blur {
                radius,
                transparency,
            })
        };
        match self {
            Preset::AutoContrast => Adjust::Auto { each: false },
            Preset::AutoLevels => Adjust::Auto { each: true },
            Preset::Invert => Adjust::Invert,
            Preset::Gray => Adjust::Gray,
            Preset::SharpenWeak => sharpen(0.6, 100.0, 0.0),
            Preset::SharpenStrong => sharpen(0.8, 200.0, 0.0),
            Preset::SharpenEdges => sharpen(0.6, 150.0, 15.0),
            Preset::BlurWeak => blur(0.4, 0.0),
            Preset::BlurStrong => blur(0.8, 0.0),
            Preset::BlurSoft => blur(5.0, 65.0),
        }
    }
}

/// 調整の中身。
#[derive(Debug, Clone, PartialEq)]
pub enum Adjust {
    /// 明るさの幅をいっぱいに広げる。`each` なら、赤・緑・青を別々に。
    Auto {
        each: bool,
    },
    /// 赤・緑・青のレベル。
    Levels([Level; 3]),
    Brightness(Brightness),
    Hue(Hue),
    Invert,
    Gray,
    Sharpen(Sharpen),
    Blur(Blur),
}

/// `black`〜`white` を、`low`〜`high` に広げる（縮める）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub black: u8,
    pub white: u8,
    /// 1 より大きいと、中間が明るくなる。
    pub gamma: f32,
    /// `high` より大きければ、明暗が逆になる。
    pub low: u8,
    pub high: u8,
}

impl Default for Level {
    fn default() -> Self {
        Self {
            black: 0,
            white: 255,
            gamma: 1.0,
            low: 0,
            high: 255,
        }
    }
}

impl Level {
    fn at(&self, value: u8) -> f32 {
        let (black, white) = (f32::from(self.black), f32::from(self.white));
        let t = ((f32::from(value) - black) / (white - black).max(1.0)).clamp(0.0, 1.0);
        let (low, high) = (f32::from(self.low), f32::from(self.high));
        low + (high - low) * t.powf(1.0 / self.gamma)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Brightness {
    /// −255〜255。画素の値（0〜255）に、そのまま足す。
    pub brightness: f32,
    /// −255〜255。−255 で灰色だけ、255 で白と黒だけになる。
    pub contrast: f32,
    /// 0.4〜2.5。1 より大きいと明るくなる。
    pub gamma: f32,
}

impl Default for Brightness {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 0.0,
            gamma: 1.0,
        }
    }
}

impl Brightness {
    /// 明るさとコントラストの範囲（MassiGra と同じ）。
    pub const MAX: f32 = 255.0;

    fn at(&self, value: u8) -> f32 {
        let v = (f32::from(value) / 255.0).powf(1.0 / self.gamma) + self.brightness / 255.0;
        // 0 で 1倍、−255 で 0倍、255 で白と黒だけになる傾き。同じ大きさの + と − は、ちょうど逆の倍率になる。
        // 255 ちょうどでは無限になるので、その手前で止める。
        let angle = (self.contrast.min(254.7) + Self::MAX) / 1020.0 * std::f32::consts::PI;
        let slope = angle.tan();
        ((v - 0.5) * slope + 0.5) * 255.0
    }
}

/// 色をグレイにするときの、明るさの決め方。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GrayMethod {
    /// 目で見た明るさに近い重み。
    #[default]
    Luma,
    /// 赤・緑・青の平均。
    Average,
    /// いちばん大きい値と小さい値の真ん中。
    Middle,
}

impl GrayMethod {
    pub const ALL: [GrayMethod; 3] = [GrayMethod::Luma, GrayMethod::Average, GrayMethod::Middle];

    pub const fn label(self) -> &'static str {
        match self {
            GrayMethod::Luma => "hue-gray-luma",
            GrayMethod::Average => "hue-gray-average",
            GrayMethod::Middle => "hue-gray-middle",
        }
    }

    #[inline(always)]
    fn of(self, [r, g, b]: &Block) -> Lane {
        match self {
            GrayMethod::Luma => lane(|i| r[i] * 0.299 + g[i] * 0.587 + b[i] * 0.114),
            GrayMethod::Average => lane(|i| (r[i] + g[i] + b[i]) / 3.0),
            GrayMethod::Middle => {
                lane(|i| (r[i].max(g[i]).max(b[i]) + r[i].min(g[i]).min(b[i])) / 2.0)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Hue {
    /// 色合いを回す角度（−180〜180）。`unify` なら、そろえる色合い（0〜360）。
    pub hue: f32,
    /// 鮮やかさ（−100〜100）。`unify` なら 0〜100。
    pub saturation: f32,
    /// 明るさ（−100〜100）。
    pub lightness: f32,
    /// 全体を同じ色合いにする。
    pub unify: bool,
    pub gray: GrayMethod,
}

/// 色合いの計算を、まとめて行う画素の数。CPU の、いくつかの値を一度に計算する命令を使えるように、
/// 分かれ道のない短いくり返しを並べて書く。
const LANES: usize = 16;
type Lane = [f32; LANES];
/// 0〜1 の、赤・緑・青。
type Block = [Lane; 3];

#[inline(always)]
fn lane(f: impl Fn(usize) -> f32) -> Lane {
    let mut out = [0.0; LANES];
    for (i, v) in out.iter_mut().enumerate() {
        *v = f(i);
    }
    out
}

/// −6〜12 の色合いを、0〜6 に収める。
#[inline(always)]
fn wrapped(hue: f32) -> f32 {
    let hue = if hue < 0.0 { hue + 6.0 } else { hue };
    if hue >= 6.0 { hue - 6.0 } else { hue }
}

/// 色を、色合い（0〜6）、鮮やかさ、明るさ（HSL）に直す。
#[inline(always)]
fn to_hsl([r, g, b]: &Block) -> Block {
    let max = lane(|i| r[i].max(g[i]).max(b[i]));
    let min = lane(|i| r[i].min(g[i]).min(b[i]));
    let hue = lane(|i| {
        let range = (max[i] - min[i]).max(f32::EPSILON);
        let (red, green) = ((g[i] - b[i]) / range, (b[i] - r[i]) / range + 2.0);
        let blue = (r[i] - g[i]) / range + 4.0;
        let hue = if max[i] == g[i] { green } else { blue };
        wrapped(if max[i] == r[i] { red } else { hue })
    });
    let saturation = lane(|i| {
        let (sum, range) = (max[i] + min[i], max[i] - min[i]);
        range / (1.0 - (sum - 1.0).abs()).max(f32::EPSILON)
    });
    [hue, saturation, lane(|i| (max[i] + min[i]) / 2.0)]
}

#[inline(always)]
fn from_hsl([hue, saturation, lightness]: &Block) -> Block {
    let range = lane(|i| saturation[i] * (1.0 - (2.0 * lightness[i] - 1.0).abs()));
    // 赤・緑・青が、それぞれ色合いの 0・2・4 で最大になる山。
    let channel = |center: f32| {
        lane(|i| {
            let away = wrapped(hue[i] - center);
            let away = away.min(6.0 - away);
            lightness[i] + range[i] * ((2.0 - away).clamp(0.0, 1.0) - 0.5)
        })
    };
    [channel(0.0), channel(2.0), channel(4.0)]
}

impl Hue {
    #[inline(always)]
    fn apply(&self, color: &Block) -> Block {
        let gray = self.gray.of(color);
        let turn = (self.hue / 60.0).rem_euclid(6.0);
        let mut out = if self.unify {
            from_hsl(&[[turn; LANES], [self.saturation / 100.0; LANES], gray])
        } else {
            let mut turned = *color;
            if self.hue != 0.0 {
                let [h, s, l] = to_hsl(color);
                turned = from_hsl(&[lane(|i| wrapped(h[i] + turn)), s, l]);
            }
            let gray = self.gray.of(&turned);
            let mut strength = [1.0 + self.saturation / 100.0; LANES];
            if self.saturation > 0.0 {
                strength = [1.0 + self.saturation / 50.0; LANES];
                // 0〜1 からはみ出すと色合いが変わるので、その手前で止める。
                for c in &turned {
                    strength = lane(|i| {
                        let diff = c[i] - gray[i];
                        let room = if diff > 0.0 { 1.0 - gray[i] } else { gray[i] };
                        let limit = (room / diff.abs().max(1e-4)).max(1.0);
                        let limited = strength[i].min(limit);
                        if diff.abs() > 1e-4 {
                            limited
                        } else {
                            strength[i]
                        }
                    });
                }
            }
            turned.map(|c| lane(|i| gray[i] + (c[i] - gray[i]) * strength[i]))
        };
        let light = self.lightness / 100.0;
        for c in &mut out {
            *c = match light > 0.0 {
                true => lane(|i| c[i] + (1.0 - c[i]) * light),
                false => lane(|i| c[i] * (1.0 + light)),
            };
        }
        out
    }

    #[inline(always)]
    fn change_row(&self, row: &mut [u8]) {
        for pixels in row.as_chunks_mut::<4>().0.chunks_mut(LANES) {
            let mut block: Block = [[0.0; LANES]; 3];
            for (i, p) in pixels.iter().enumerate() {
                for c in 0..3 {
                    block[c][i] = f32::from(p[c]) / 255.0;
                }
            }
            let out = self.apply(&block);
            let bytes = out.map(|c| {
                let mut bytes = [0u8; LANES];
                for (to, v) in bytes.iter_mut().zip(c) {
                    *to = (v * 255.0 + 0.5) as u8;
                }
                bytes
            });
            for (i, p) in pixels.iter_mut().enumerate() {
                for c in 0..3 {
                    p[c] = bytes[c][i];
                }
            }
        }
    }
}

/// アンシャープマスク。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sharpen {
    /// ぼかす強さ（標準偏差。画素）。
    pub radius: f32,
    /// 強さ（%）。
    pub amount: f32,
    /// これより差の小さい所は変えない（0〜255）。
    pub threshold: f32,
}

impl Default for Sharpen {
    fn default() -> Self {
        Self {
            radius: 0.8,
            amount: 100.0,
            threshold: 0.0,
        }
    }
}

/// ガウスぼかし。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Blur {
    /// 強さ（標準偏差。画素）。
    pub radius: f32,
    /// 元の画像を残す割合（%）。
    pub transparency: f32,
}

impl Default for Blur {
    fn default() -> Self {
        Self {
            radius: 1.0,
            transparency: 0.0,
        }
    }
}

/// 赤・緑・青の、値ごとの画素の数。すっかり透明な画素は数えない。
#[derive(Clone, PartialEq)]
pub struct Histogram(pub [[u64; 256]; 3]);

impl Histogram {
    pub fn of(image: &RgbaImage, area: Option<Area>) -> Self {
        let area = area.unwrap_or_else(|| whole(image));
        let stride = image.width() as usize * 4;
        let (left, width) = (area.x as usize * 4, area.width as usize * 4);
        let rows: Vec<&[u8]> = image
            .as_raw()
            .chunks_exact(stride)
            .skip(area.y as usize)
            .take(area.height as usize)
            .collect();
        let chunk = rows.len().div_ceil(crate::resample::max_threads()).max(1);
        let count = |rows: &[&[u8]]| {
            let mut counts = [[0u64; 256]; 3];
            for row in rows {
                for p in row[left..left + width].as_chunks::<4>().0 {
                    if p[3] > 0 {
                        for (counts, v) in counts.iter_mut().zip(p) {
                            counts[usize::from(*v)] += 1;
                        }
                    }
                }
            }
            counts
        };
        let mut total = [[0u64; 256]; 3];
        std::thread::scope(|s| {
            let count = &count;
            let parts: Vec<_> = rows
                .chunks(chunk)
                .map(|part| s.spawn(move || count(part)))
                .collect();
            for part in parts {
                let part = part.join().expect("histogram thread");
                for (total, part) in total.as_flattened_mut().iter_mut().zip(part.as_flattened()) {
                    *total += part;
                }
            }
        });
        Self(total)
    }

    /// 赤・緑・青を合わせたもの。
    pub fn merged(&self) -> [u64; 256] {
        std::array::from_fn(|i| self.0.iter().map(|c| c[i]).sum())
    }

    /// 自動で決めた、赤・緑・青のレベル。
    pub fn auto(&self, each: bool) -> [Level; 3] {
        match each {
            true => self.0.each_ref().map(auto_level),
            false => [auto_level(&self.merged()); 3],
        }
    }
}

/// 使われている幅を、いっぱいに広げるレベル。
pub fn auto_level(counts: &[u64; 256]) -> Level {
    let total: u64 = counts.iter().sum();
    let skip = (total as f64 * AUTO_CLIP) as u64;
    // 端から数えて、無視する数を超えたところ。
    let passed = |seen: &mut u64, v: u8| {
        *seen += counts[usize::from(v)];
        *seen > skip
    };
    let (mut dark, mut bright) = (0, 0);
    let black = (0..=255).find(|v| passed(&mut dark, *v));
    let white = (0..=255).rev().find(|v| passed(&mut bright, *v));
    match (black, white) {
        (Some(black), Some(white)) if black < white => Level {
            black,
            white,
            ..Default::default()
        },
        // 1色だけなら、広げようがない。
        _ => Level::default(),
    }
}

fn whole(image: &RgbaImage) -> Area {
    Area {
        x: 0,
        y: 0,
        width: image.width(),
        height: image.height(),
    }
}

/// 四捨五入する（範囲の外は、`as` が端の値にする）。
fn to_u8(v: f32) -> u8 {
    (v + 0.5) as u8
}

/// 1行の画素の色を変える仕事。
type RowChange = Box<dyn Fn(&mut [u8]) + Send + Sync>;

fn each_pixel(change: impl Fn([u8; 3]) -> [u8; 3] + Send + Sync + 'static) -> RowChange {
    Box::new(move |row| {
        for p in row.as_chunks_mut::<4>().0 {
            let [r, g, b] = change([p[0], p[1], p[2]]);
            *p = [r, g, b, p[3]];
        }
    })
}

impl Adjust {
    /// 周りの画素を使わない調整なら、その仕事。自動の調整は、先に `settled` で値を決めておくこと。
    fn row_change(&self) -> Option<RowChange> {
        let table =
            |f: &dyn Fn(u8) -> f32| -> [u8; 256] { std::array::from_fn(|i| to_u8(f(i as u8))) };
        Some(match *self {
            Adjust::Levels(levels) => {
                let [tr, tg, tb] = levels.map(|l| table(&|v| l.at(v)));
                each_pixel(move |[r, g, b]| {
                    [tr[usize::from(r)], tg[usize::from(g)], tb[usize::from(b)]]
                })
            }
            Adjust::Brightness(b) => {
                let table = table(&|v| b.at(v));
                each_pixel(move |c| c.map(|v| table[usize::from(v)]))
            }
            Adjust::Invert => each_pixel(|c| c.map(|v| 255 - v)),
            Adjust::Gray => each_pixel(|[r, g, b]| {
                let sum = u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114;
                [((sum + 500) / 1000) as u8; 3]
            }),
            Adjust::Hue(hue) => Box::new(move |row| {
                filter::fast(
                    #[inline(always)]
                    || hue.change_row(row),
                )
            }),
            Adjust::Auto { .. } | Adjust::Sharpen(_) | Adjust::Blur(_) => return None,
        })
    }

    /// 自動の調整なら、画像を見て決めたレベルにする。
    fn settled(&self, image: &RgbaImage, area: Option<Area>) -> Adjust {
        match self {
            Adjust::Auto { each } => Adjust::Levels(Histogram::of(image, area).auto(*each)),
            other => other.clone(),
        }
    }

    /// 周りの画素を使う調整なら、その強さと仕上げ方。
    fn finish(&self) -> Option<(f32, Finish)> {
        match self {
            Adjust::Sharpen(s) => Some((
                s.radius,
                Finish::Sharpen {
                    amount: s.amount / 100.0,
                    threshold: s.threshold,
                },
            )),
            Adjust::Blur(b) => Some((
                b.radius,
                Finish::Blur {
                    keep: b.transparency / 100.0,
                },
            )),
            _ => None,
        }
    }

    /// `scale` 倍に縮めた画像に、同じ見た目の調整をするための値。
    fn for_scale(&self, scale: f32) -> Adjust {
        match self.clone() {
            Adjust::Sharpen(s) => Adjust::Sharpen(Sharpen {
                radius: s.radius * scale,
                ..s
            }),
            Adjust::Blur(b) => Adjust::Blur(Blur {
                radius: b.radius * scale,
                ..b
            }),
            other => other,
        }
    }
}

/// 画像に行う調整を、すぐ計算できるように用意したもの。
pub struct Ready {
    /// 加工する範囲。
    area: Region,
    kind: ReadyKind,
}

enum ReadyKind {
    Pixels(RowChange),
    Filter(Filter),
    Nothing,
}

impl Ready {
    /// `area` が None なら全体。
    pub fn new(image: &RgbaImage, area: Option<Area>, adjust: &Adjust) -> Self {
        let region = area.unwrap_or_else(|| whole(image)).into();
        let kind = match adjust.finish() {
            Some((sigma, finish)) => match Filter::new(image, region, sigma, finish) {
                Some(filter) => ReadyKind::Filter(filter),
                None => ReadyKind::Nothing,
            },
            None => match adjust.settled(image, area).row_change() {
                Some(change) => ReadyKind::Pixels(change),
                None => ReadyKind::Nothing,
            },
        };
        Self { area: region, kind }
    }

    /// 画像の全体に行う。
    fn run(&self, image: &RgbaImage) -> RgbaImage {
        let mut out = image.clone();
        let area = self.area;
        match &self.kind {
            ReadyKind::Pixels(change) => {
                let stride = image.width() as usize * 4;
                let rows = area.y as usize * stride..(area.y + area.height) as usize * stride;
                let columns = area.x as usize * 4..(area.x + area.width) as usize * 4;
                let buffer: &mut [u8] = &mut out;
                for_rows(&mut buffer[rows], stride, |_, row| {
                    change(&mut row[columns.clone()]);
                });
            }
            ReadyKind::Filter(filter) => filter.run_in(image, area, &mut out),
            ReadyKind::Nothing => {}
        }
        out
    }

    /// 調整した画像の `x`, `y` の色。
    pub fn pixel(&self, image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
        let mut out = Vec::with_capacity(4);
        let part = Region {
            x,
            y,
            width: 1,
            height: 1,
        };
        self.part(image, part, &mut out);
        [out[0], out[1], out[2], out[3]]
    }

    /// 加工した画像の `part` の所だけを、空の `out` に入れる。このスレッドだけで計算する。
    fn part(&self, image: &RgbaImage, part: Region, out: &mut Vec<u8>) {
        cut(image, part, out);
        let Some(inner) = overlap(self.area, part) else {
            return;
        };
        let stride = part.width as usize * 4;
        let (x, y) = ((inner.x - part.x) as usize, (inner.y - part.y) as usize);
        let out = &mut out[y * stride + x * 4..];
        match &self.kind {
            ReadyKind::Pixels(change) => {
                for row in out.chunks_mut(stride).take(inner.height as usize) {
                    change(&mut row[..inner.width as usize * 4]);
                }
            }
            ReadyKind::Filter(filter) => filter.rows(image, inner, out, stride),
            ReadyKind::Nothing => {}
        }
    }
}

impl From<Area> for Region {
    fn from(a: Area) -> Self {
        Self {
            x: a.x,
            y: a.y,
            width: a.width,
            height: a.height,
        }
    }
}

/// `area`（None なら全体）を調整した画像。
pub fn run(image: &RgbaImage, area: Option<Area>, adjust: &Adjust) -> RgbaImage {
    Ready::new(image, area, adjust).run(image)
}

/// 調整した画像を、画面に出す大きさにしたもの。結果は、`run` の全体に `show` をして `resize` したものと
/// 同じだが、画面に出す所だけを少しずつ計算するので、大きい画像でも速く、メモリも使わない。
/// `ready` は `image` から用意したもの（None なら元のまま）。`show` は、画面の色に直す仕事（行の並んだ画素を渡す）。`opaque` は、`image` に透明な画素が無いか。
pub fn scaled(
    image: &RgbaImage,
    ready: Option<&Ready>,
    params: &Params,
    opaque: bool,
    show: impl Fn(&mut [u8]) + Sync,
) -> RgbaImage {
    resample::resize_parts(image.dimensions(), params, opaque, |part, out| {
        match ready {
            Some(ready) => ready.part(image, part, out),
            None => cut(image, part, out),
        }
        show(out);
    })
}

/// 縮めた `small` を、元の大きさが `size` の画像と同じ見た目に調整する。
pub fn run_small(
    small: &RgbaImage,
    size: (u32, u32),
    area: Option<Area>,
    adjust: &Adjust,
) -> RgbaImage {
    let scale = small.width() as f32 / size.0 as f32;
    let (sx, sy) = (scale, small.height() as f32 / size.1 as f32);
    let to = |v: u32, s: f32, max: u32| ((v as f32 * s).round() as u32).min(max);
    let area = area.map(|a| {
        let (x, y) = (
            to(a.x, sx, small.width() - 1),
            to(a.y, sy, small.height() - 1),
        );
        Area {
            x,
            y,
            width: (to(a.x + a.width, sx, small.width()).max(x + 1)) - x,
            height: (to(a.y + a.height, sy, small.height()).max(y + 1)) - y,
        }
    });
    run(small, area, &adjust.for_scale(scale))
}

/// 画像の `part` の所を、`out` の後ろに足す。
fn cut(image: &RgbaImage, part: Region, out: &mut Vec<u8>) {
    let stride = image.width() as usize * 4;
    let row = part.width as usize * 4;
    out.reserve(row * part.height as usize);
    for y in part.y..part.y + part.height {
        let start = y as usize * stride + part.x as usize * 4;
        out.extend_from_slice(&image.as_raw()[start..start + row]);
    }
}

fn overlap(a: Region, b: Region) -> Option<Region> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (x < right && y < bottom).then(|| Region {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn one(color: [u8; 4], adjust: Adjust) -> [u8; 4] {
        let image = RgbaImage::from_pixel(1, 1, Rgba(color));
        run(&image, None, &adjust).get_pixel(0, 0).0
    }

    #[test]
    fn neutral_settings_change_nothing() {
        let image = RgbaImage::from_fn(64, 64, |x, y| {
            Rgba([(x * 4) as u8, (y * 4) as u8, (x * y % 256) as u8, 200])
        });
        for adjust in [
            Adjust::Levels([Level::default(); 3]),
            Adjust::Brightness(Brightness::default()),
            Adjust::Hue(Hue::default()),
        ] {
            assert!(run(&image, None, &adjust) == image, "{adjust:?}");
        }
        // 色合いを1周させても、元の色に戻る（丸めの誤差だけ）。
        let turned = Hue {
            hue: 360.0,
            ..Default::default()
        };
        let out = run(&image, None, &Adjust::Hue(turned));
        assert!(
            out.iter()
                .zip(image.iter())
                .all(|(a, b)| a.abs_diff(*b) <= 1)
        );
    }

    #[test]
    fn colors_are_changed_and_alpha_is_kept() {
        assert_eq!(one([10, 200, 0, 7], Adjust::Invert), [245, 55, 255, 7]);
        assert_eq!(one([255, 0, 0, 7], Adjust::Gray), [76, 76, 76, 7]);
        assert_eq!(one([0, 255, 0, 255], Adjust::Gray), [150, 150, 150, 255]);
        let hue = |hue, saturation, lightness, unify| {
            Adjust::Hue(Hue {
                hue,
                saturation,
                lightness,
                unify,
                gray: GrayMethod::Luma,
            })
        };
        let red = [255, 0, 0, 255];
        assert_eq!(one(red, hue(120.0, 0.0, 0.0, false)), [0, 255, 0, 255]);
        assert_eq!(one(red, hue(-120.0, 0.0, 0.0, false)), [0, 0, 255, 255]);
        assert_eq!(one(red, hue(0.0, -100.0, 0.0, false)), [76, 76, 76, 255]);
        assert_eq!(one(red, hue(0.0, 0.0, 100.0, false)), [255; 4]);
        assert_eq!(one(red, hue(0.0, 0.0, -100.0, false)), [0, 0, 0, 255]);
        // 鮮やかさを上げても、灰色に色は付かず、色はあふれない。
        assert_eq!(
            one([90, 90, 90, 255], hue(0.0, 100.0, 0.0, false)),
            [90, 90, 90, 255]
        );
        let vivid = one([200, 100, 100, 255], hue(0.0, 100.0, 0.0, false));
        assert!(vivid[0] > 200 && vivid[1] < 100 && vivid[1] == vivid[2]);
        // 色をそろえると、灰色も青くなる。
        let blue = one([128, 128, 128, 255], hue(240.0, 50.0, 0.0, true));
        assert!(blue[2] > blue[0] && blue[0] == blue[1], "{blue:?}");
    }

    #[test]
    fn levels_and_brightness() {
        let level = Level {
            black: 50,
            white: 150,
            ..Default::default()
        };
        assert_eq!(
            [0, 50, 100, 150, 255].map(|v| to_u8(level.at(v))),
            [0, 0, 128, 255, 255]
        );
        let reversed = Level {
            low: 255,
            high: 0,
            ..Default::default()
        };
        assert_eq!(to_u8(reversed.at(10)), 245);
        let bright = Level {
            gamma: 2.0,
            ..Default::default()
        };
        assert_eq!(to_u8(bright.at(64)), 128);
        let with = |brightness, contrast, gamma, v| {
            to_u8(
                Brightness {
                    brightness,
                    contrast,
                    gamma,
                }
                .at(v),
            )
        };
        assert_eq!(with(26.0, 0.0, 1.0, 100), 126);
        assert_eq!(
            (with(255.0, 0.0, 1.0, 0), with(-255.0, 0.0, 1.0, 255)),
            (255, 0)
        );
        assert_eq!(with(0.0, -255.0, 1.0, 10), 128);
        assert_eq!(
            (with(0.0, 255.0, 1.0, 127), with(0.0, 255.0, 1.0, 128)),
            (0, 255)
        );
        assert!(with(0.0, 0.0, 2.5, 60) > 60 && with(0.0, 0.0, 0.4, 60) < 60);
    }

    #[test]
    fn automatic_levels_use_the_whole_range() {
        let image = RgbaImage::from_fn(100, 100, |x, _| {
            Rgba([50 + x as u8, 100 + x as u8, 80, 255])
        });
        let out = run(&image, None, &Adjust::Auto { each: true });
        let ends = |img: &RgbaImage, c: usize| (img.get_pixel(0, 0)[c], img.get_pixel(99, 0)[c]);
        assert_eq!((ends(&out, 0), ends(&out, 1)), ((0, 255), (0, 255)));
        // 1つの値しかない色は、変えない。
        assert_eq!(ends(&out, 2), (80, 80));
        let out = run(&image, None, &Adjust::Auto { each: false });
        assert_eq!((ends(&out, 0).0, ends(&out, 1).1), (0, 255));
        assert!(ends(&out, 0).1 < 255 && ends(&out, 1).0 > 0);
        // 透明な画素は数えない。
        let clear = RgbaImage::from_pixel(4, 4, Rgba([9, 9, 9, 0]));
        assert_eq!(Histogram::of(&clear, None).merged(), [0; 256]);
    }

    /// 画面に出す所だけの計算が、全体を計算してから縮めたものと、少しも違わない。
    #[test]
    fn the_preview_is_the_same_as_the_result() {
        use crate::resample::Method;
        let noise = |x: u32, y: u32, k: u32| (x * 7919 + y * 104_729 + k * 31).wrapping_pow(2);
        let area = Area {
            x: 31,
            y: 57,
            width: 120,
            height: 300,
        };
        let hue = Hue {
            hue: 70.0,
            saturation: 40.0,
            ..Default::default()
        };
        let brightness = Brightness {
            brightness: 30.0,
            contrast: 80.0,
            gamma: 1.3,
        };
        for opaque in [true, false] {
            let image = RgbaImage::from_fn(211, 507, |x, y| {
                let alpha = if opaque { 255 } else { noise(x, y, 3) as u8 };
                let c = |k| (noise(x, y, k) >> 3) as u8;
                Rgba([c(0), c(1), c(2), alpha])
            });
            let region = |x, y, width, height| Region {
                x,
                y,
                width,
                height,
            };
            for (dst_width, dst_height, region) in [
                (60, 144, Region::full(60, 144)),
                (211, 507, region(20, 100, 150, 200)),
                (422, 1014, region(300, 500, 100, 200)),
            ] {
                let params = Params {
                    dst_width,
                    dst_height,
                    region,
                    method: Method::Lanczos3,
                    linear_light: false,
                };
                for adjust in [
                    Adjust::Brightness(brightness),
                    Adjust::Hue(hue),
                    Adjust::Auto { each: true },
                    Preset::SharpenStrong.adjust(),
                    Preset::BlurSoft.adjust(),
                    Adjust::Blur(Blur {
                        radius: 14.0,
                        transparency: 0.0,
                    }),
                ] {
                    for area in [None, Some(area)] {
                        // 画面の色に直す代わりに、赤と青を入れ替える。
                        let show = |raw: &mut [u8]| raw.chunks_mut(4).for_each(|p| p.swap(0, 2));
                        let mut all = run(&image, area, &adjust);
                        let one = all.get_pixel(40, 90).0;
                        show(&mut all);
                        let want = resample::resize(&all, &params);
                        let ready = Ready::new(&image, area, &adjust);
                        let got = scaled(&image, Some(&ready), &params, opaque, show);
                        assert!(got == want, "{adjust:?} {dst_width} {area:?} {opaque}");
                        assert_eq!(ready.pixel(&image, 40, 90), one, "{adjust:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn only_the_area_changes() {
        let image = RgbaImage::from_fn(80, 60, |x, y| {
            let v = if (x / 3 + y / 5) % 2 == 0 { 40 } else { 220 };
            Rgba([v, v, 255 - v, 255])
        });
        let area = Area {
            x: 20,
            y: 10,
            width: 30,
            height: 25,
        };
        for adjust in [
            Adjust::Invert,
            Preset::SharpenStrong.adjust(),
            Preset::BlurSoft.adjust(),
        ] {
            let all = run(&image, None, &adjust);
            let part = run(&image, Some(area), &adjust);
            for (x, y, p) in part.enumerate_pixels() {
                let inside = (20..50).contains(&x) && (10..35).contains(&y);
                let want = if inside { &all } else { &image };
                assert_eq!(p, want.get_pixel(x, y), "{adjust:?} {x},{y}");
            }
        }
    }
}
