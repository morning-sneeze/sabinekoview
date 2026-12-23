//! 色の調整と、シャープ・ぼかし（シート No.64〜No.72）。ファイルの色の値のまま計算し、不透明度は変えない
//! （ぼかしは、不透明度もぼかす）。

use image::{RgbaImage, imageops};
use serde::{Deserialize, Serialize};

use crate::filter::{self, for_rows};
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
    /// −100〜100。
    pub brightness: f32,
    /// −100〜100。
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
    fn at(&self, value: u8) -> f32 {
        let v = (f32::from(value) / 255.0).powf(1.0 / self.gamma) + self.brightness / 200.0;
        // 0 で 1倍、−100 で 0倍、100 で白と黒だけになる傾き。
        // 100 ちょうどでは無限になるので、その手前で止める。
        let angle = (self.contrast.min(99.9) + 100.0) / 400.0 * std::f32::consts::PI;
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

    fn of(self, [r, g, b]: [f32; 3]) -> f32 {
        match self {
            GrayMethod::Luma => r * 0.299 + g * 0.587 + b * 0.114,
            GrayMethod::Average => (r + g + b) / 3.0,
            GrayMethod::Middle => (r.max(g).max(b) + r.min(g).min(b)) / 2.0,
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

/// 0〜1 の色を、色合い（0〜6）、鮮やかさ、明るさ（HSL）に直す。
fn to_hsl([r, g, b]: [f32; 3]) -> [f32; 3] {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (sum, range) = (max + min, max - min);
    if range <= 0.0 {
        return [0.0, 0.0, max];
    }
    let hue = if max == r {
        (g - b) / range
    } else if max == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    let saturation = range / (1.0 - (sum - 1.0).abs()).max(f32::EPSILON);
    [hue.rem_euclid(6.0), saturation, sum / 2.0]
}

fn from_hsl([hue, saturation, lightness]: [f32; 3]) -> [f32; 3] {
    let range = saturation * (1.0 - (2.0 * lightness - 1.0).abs());
    // 赤・緑・青が、それぞれ色合いの 0・2・4 で最大になる山。
    let channel = |center: f32| {
        let away = (hue - center).rem_euclid(6.0);
        let away = away.min(6.0 - away);
        lightness + range * ((2.0 - away).clamp(0.0, 1.0) - 0.5)
    };
    [channel(0.0), channel(2.0), channel(4.0)]
}

impl Hue {
    fn apply(&self, color: [f32; 3]) -> [f32; 3] {
        let gray = self.gray.of(color);
        let mut out = if self.unify {
            from_hsl([
                (self.hue / 60.0).rem_euclid(6.0),
                self.saturation / 100.0,
                gray,
            ])
        } else {
            let mut turned = color;
            if self.hue != 0.0 {
                let [h, s, l] = to_hsl(color);
                turned = from_hsl([(h + self.hue / 60.0).rem_euclid(6.0), s, l]);
            }
            let gray = self.gray.of(turned);
            let mut strength = 1.0 + self.saturation / 100.0;
            if strength > 1.0 {
                strength = 1.0 + (strength - 1.0) * 2.0;
                // 0〜1 からはみ出すと色合いが変わるので、その手前で止める。
                for c in turned {
                    let diff = c - gray;
                    let room = if diff > 0.0 { 1.0 - gray } else { gray };
                    if diff.abs() > 1e-4 {
                        strength = strength.min((room / diff.abs()).max(1.0));
                    }
                }
            }
            turned.map(|c| gray + (c - gray) * strength)
        };
        let light = self.lightness / 100.0;
        for c in &mut out {
            *c = match light > 0.0 {
                true => *c + (1.0 - *c) * light,
                false => *c * (1.0 + light),
            };
        }
        out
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

fn to_u8(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// `area`（None なら全体）を調整した画像。
pub fn run(image: &RgbaImage, area: Option<Area>, adjust: &Adjust) -> RgbaImage {
    let table = |f: &dyn Fn(u8) -> f32| -> [u8; 256] { std::array::from_fn(|i| to_u8(f(i as u8))) };
    let levels = |levels: [Level; 3]| {
        let tables = levels.map(|l| table(&|v| l.at(v)));
        by_pixel(image, area, move |[r, g, b]| {
            let [tr, tg, tb] = &tables;
            [tr[usize::from(r)], tg[usize::from(g)], tb[usize::from(b)]]
        })
    };
    match *adjust {
        Adjust::Auto { each } => levels(Histogram::of(image, area).auto(each)),
        Adjust::Levels(each) => levels(each),
        Adjust::Brightness(b) => {
            let table = table(&|v| b.at(v));
            by_pixel(image, area, move |c| c.map(|v| table[usize::from(v)]))
        }
        Adjust::Invert => by_pixel(image, area, |c| c.map(|v| 255 - v)),
        Adjust::Gray => by_pixel(image, area, |[r, g, b]| {
            let sum = u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114;
            [((sum + 500) / 1000) as u8; 3]
        }),
        Adjust::Hue(hue) => by_pixel(image, area, move |c| {
            let color = c.map(|v| f32::from(v) / 255.0);
            hue.apply(color).map(|v| to_u8(v * 255.0))
        }),
        Adjust::Sharpen(s) => around(image, area, s.radius, |part| {
            filter::sharpen(part, s.radius, s.amount / 100.0, s.threshold)
        }),
        Adjust::Blur(b) => around(image, area, b.radius, |part| {
            filter::blur(part, b.radius, b.transparency / 100.0)
        }),
    }
}

/// 画素ごとに色を変える。
fn by_pixel(
    image: &RgbaImage,
    area: Option<Area>,
    change: impl Fn([u8; 3]) -> [u8; 3] + Sync,
) -> RgbaImage {
    let area = area.unwrap_or_else(|| whole(image));
    let mut out = image.clone();
    let stride = image.width() as usize * 4;
    let rows = area.y as usize * stride..(area.y + area.height) as usize * stride;
    let (left, width) = (area.x as usize * 4, area.width as usize * 4);
    let buffer: &mut [u8] = &mut out;
    for_rows(&mut buffer[rows], stride, |_, row| {
        for p in row[left..left + width].as_chunks_mut::<4>().0 {
            let [r, g, b] = change([p[0], p[1], p[2]]);
            *p = [r, g, b, p[3]];
        }
    });
    out
}

/// 周りの画素も使う加工。範囲の外の画素も計算に入れ、範囲の中だけを変える。
fn around(
    image: &RgbaImage,
    area: Option<Area>,
    radius: f32,
    change: impl Fn(&RgbaImage) -> RgbaImage,
) -> RgbaImage {
    let Some(a) = area else {
        return change(image);
    };
    let reach = (radius * 3.0).ceil() as u32 + 1;
    let (x, y) = (a.x.saturating_sub(reach), a.y.saturating_sub(reach));
    let right = (a.x + a.width).saturating_add(reach).min(image.width());
    let bottom = (a.y + a.height).saturating_add(reach).min(image.height());
    let part = imageops::crop_imm(image, x, y, right - x, bottom - y).to_image();
    let changed = change(&part);
    let inner = imageops::crop_imm(&changed, a.x - x, a.y - y, a.width, a.height).to_image();
    let mut out = image.clone();
    imageops::replace(&mut out, &inner, i64::from(a.x), i64::from(a.y));
    out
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
        assert_eq!(with(20.0, 0.0, 1.0, 100), 126);
        assert_eq!(with(0.0, -100.0, 1.0, 10), 128);
        assert_eq!(
            (with(0.0, 100.0, 1.0, 127), with(0.0, 100.0, 1.0, 128)),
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
