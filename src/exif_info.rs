//! 画像に付いている撮影の情報（Exif）を読み、画面に出す文にする（シート No.202）。

use std::io::Read;
use std::path::Path;

use exif::{Exif, In, Rational, Reader, SRational, Tag, Value};

use crate::i18n::I18n;
use crate::jxl;
use crate::source;

/// 1つの項目：見出しの翻訳のキーと、値。
pub type Row = (&'static str, Text);

/// 値。言葉のものは翻訳のキーで持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    Plain(String),
    Key(&'static str),
    /// 翻訳のキーと、その中の `$value` に入れるもの。
    With(&'static str, String),
}

impl Text {
    pub fn show(&self, i18n: &I18n) -> String {
        match self {
            Text::Plain(text) => text.clone(),
            Text::Key(key) => i18n.tr(key),
            Text::With(key, value) => i18n.tr_args(key, &[("value", value)]),
        }
    }
}

/// ファイルから読む。Exif が無ければ空。
pub fn read(path: &Path) -> Vec<Row> {
    // 壊れた値で部品がパニックしても、表示は続ける。
    let exif = std::panic::catch_unwind(|| read_exif(path)).ok().flatten();
    exif.map(|e| rows(&e)).unwrap_or_default()
}

/// 解像度（DPI）。
pub fn dpi(path: &Path) -> Option<(f32, f32)> {
    let exif = std::panic::catch_unwind(|| read_exif(path))
        .ok()
        .flatten()?;
    let field = |tag| exif.get_field(tag, In::PRIMARY);
    let scale = match field(Tag::ResolutionUnit).and_then(|f| f.value.get_uint(0)) {
        None | Some(2) => 1.0,
        Some(3) => 2.54,
        Some(_) => return None,
    };
    let number = |tag| match &field(tag)?.value {
        Value::Rational(v) => v.first().map(|r| r.to_f32() * scale),
        _ => None,
    };
    let (x, y) = (number(Tag::XResolution)?, number(Tag::YResolution)?);
    (x > 0.0 && y > 0.0).then_some((x, y))
}

fn read_exif(path: &Path) -> Option<Exif> {
    let mut file = source::open(path).ok()?;
    let mut reader = Reader::new();
    // 一部の項目が壊れていても、読めるものは出す。
    reader.continue_on_error(true);
    // JPEG XL は、この部品が入れ物の形を知らないので、中身を取り出して渡す。
    let mut head = [0; 12];
    if file.read_exact(&mut head).is_ok() && jxl::is_jxl(&head) {
        let data = jxl::exif(&source::read(path).ok()?)?;
        return reader
            .read_raw(data)
            .or_else(|e| e.distill_partial_result(|_| ()))
            .ok();
    }
    file.rewind().ok()?;
    reader
        .read_from_container(&mut file)
        .or_else(|e| e.distill_partial_result(|_| ()))
        .ok()
}

fn rows(exif: &Exif) -> Vec<Row> {
    use Text::{Plain, With};
    let text = |tag| ascii(exif, tag);
    let number = |tag| rational(exif, tag);
    let mut rows = Vec::new();
    let mut add = |key, value: Option<Text>| rows.extend(value.map(|v| (key, v)));

    add("exif-date", date(exif).map(Plain));
    add(
        "exif-camera",
        camera(text(Tag::Make), text(Tag::Model)).map(Plain),
    );
    add("exif-lens", text(Tag::LensModel).map(Plain));
    add(
        "exif-exposure",
        number(Tag::ExposureTime)
            .filter(|t| *t > 0.0)
            .map(|t| With("exif-seconds", exposure(t))),
    );
    add(
        "exif-aperture",
        number(Tag::FNumber)
            .filter(|f| *f > 0.0)
            .map(|f| Plain(format!("f/{}", short(f)))),
    );
    add(
        "exif-iso",
        uint(exif, Tag::PhotographicSensitivity).map(|v| Plain(v.to_string())),
    );
    add(
        "exif-bias",
        number(Tag::ExposureBiasValue).map(|v| {
            let sign = if v > 0.0 { "+" } else { "" };
            Plain(format!("{sign}{} EV", short(v)))
        }),
    );
    add("exif-focal", focal(exif));
    add(
        "exif-program",
        choice(exif, Tag::ExposureProgram, |v| {
            Some(match v {
                1 => "exif-program-manual",
                2 => "exif-program-normal",
                3 => "exif-program-aperture",
                4 => "exif-program-shutter",
                5 => "exif-program-creative",
                6 => "exif-program-action",
                7 => "exif-program-portrait",
                8 => "exif-program-landscape",
                _ => return None,
            })
        }),
    );
    add(
        "exif-metering",
        choice(exif, Tag::MeteringMode, |v| {
            Some(match v {
                1 => "exif-metering-average",
                2 => "exif-metering-center",
                3 => "exif-metering-spot",
                4 => "exif-metering-multi-spot",
                5 => "exif-metering-pattern",
                6 => "exif-metering-partial",
                _ => return None,
            })
        }),
    );
    add(
        "exif-flash",
        choice(exif, Tag::Flash, |v| {
            Some(match v & 1 {
                1 => "exif-flash-fired",
                _ => "exif-flash-off",
            })
        }),
    );
    add(
        "exif-white-balance",
        choice(exif, Tag::WhiteBalance, |v| match v {
            0 => Some("exif-auto"),
            1 => Some("exif-manual"),
            _ => None,
        }),
    );
    add("exif-software", text(Tag::Software).map(Plain));
    add("exif-artist", text(Tag::Artist).map(Plain));
    add("exif-copyright", text(Tag::Copyright).map(Plain));
    add("exif-description", text(Tag::ImageDescription).map(Plain));
    add("exif-location", location(exif).map(Plain));
    add("exif-altitude", altitude(exif).map(Plain));
    rows
}

fn value(exif: &Exif, tag: Tag) -> Option<&Value> {
    exif.get_field(tag, In::PRIMARY).map(|f| &f.value)
}

/// 文字。後ろの空白や、文字の終わりの印の後は除く。
fn ascii(exif: &Exif, tag: Tag) -> Option<String> {
    let Value::Ascii(parts) = value(exif, tag)? else {
        return None;
    };
    let parts: Vec<_> = parts
        .iter()
        .map(|p| String::from_utf8_lossy(p).trim().to_owned())
        .filter(|p| !p.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" / "))
}

fn uint(exif: &Exif, tag: Tag) -> Option<u32> {
    value(exif, tag)?.get_uint(0)
}

fn choice(exif: &Exif, tag: Tag, name: impl Fn(u32) -> Option<&'static str>) -> Option<Text> {
    name(uint(exif, tag)?).map(Text::Key)
}

fn rationals(exif: &Exif, tag: Tag) -> Option<Vec<f64>> {
    let values: Vec<f64> = match value(exif, tag)? {
        Value::Rational(v) => v.iter().map(Rational::to_f64).collect(),
        Value::SRational(v) => v.iter().map(SRational::to_f64).collect(),
        _ => return None,
    };
    // 分母が 0 の値は「分からない」の印に使われる。
    values.iter().all(|v| v.is_finite()).then_some(values)
}

fn rational(exif: &Exif, tag: Tag) -> Option<f64> {
    rationals(exif, tag)?.first().copied()
}

/// 小数第1位まで。整数なら小数点を付けない。
fn short(v: f64) -> String {
    let text = format!("{v:.1}");
    let text = text.strip_suffix(".0").unwrap_or(&text);
    if text == "-0" { "0" } else { text }.to_owned()
}

/// 露出時間（秒）。短いものは分数にする。
fn exposure(seconds: f64) -> String {
    if seconds < 0.3 {
        format!("1/{}", (1.0 / seconds).round())
    } else {
        short(seconds)
    }
}

/// メーカーと機種。機種にメーカーの名前が入っていれば、くり返さない。
fn camera(make: Option<String>, model: Option<String>) -> Option<String> {
    match (make, model) {
        (Some(make), Some(model)) => {
            let first = make.split_whitespace().next().unwrap_or_default();
            let repeated = model.to_lowercase().starts_with(&first.to_lowercase());
            Some(if repeated {
                model
            } else {
                format!("{make} {model}")
            })
        }
        (make, model) => model.or(make),
    }
}

/// 撮影日時。無ければ、作った日時。
fn date(exif: &Exif) -> Option<String> {
    let (text, zone) = match ascii(exif, Tag::DateTimeOriginal) {
        Some(text) => (text, ascii(exif, Tag::OffsetTimeOriginal)),
        None => (ascii(exif, Tag::DateTime)?, ascii(exif, Tag::OffsetTime)),
    };
    // 「2026:12:23 10:20:30」の形。中身が空のもの（0000 や空白だけ）は出さない。
    let (day, time) = text.split_once(' ')?;
    if !day.contains(|c: char| ('1'..='9').contains(&c)) {
        return None;
    }
    let zone = zone.map(|z| format!(" ({z})")).unwrap_or_default();
    Some(format!("{} {time}{zone}", day.replace(':', "-")))
}

/// 焦点距離。35mm 換算が違えば添える。
fn focal(exif: &Exif) -> Option<Text> {
    let real = rational(exif, Tag::FocalLength).filter(|f| *f > 0.0);
    let full = uint(exif, Tag::FocalLengthIn35mmFilm).filter(|f| *f > 0);
    let real = real.map(|f| format!("{} mm", short(f)));
    let full = full.map(|f| format!("{f} mm"));
    match (real, full) {
        (Some(real), Some(full)) if real != full => {
            Some(Text::With("exif-focal-both", format!("{real} / {full}")))
        }
        (None, Some(full)) => Some(Text::With("exif-focal-full", full)),
        (real, _) => real.map(Text::Plain),
    }
}

/// 緯度と経度。地図のサイトにそのまま貼れる、小数の度の形。
fn location(exif: &Exif) -> Option<String> {
    let degrees = |tag, reference, negative: &str| {
        let parts = rationals(exif, tag)?;
        let total: f64 = parts
            .iter()
            .zip([1.0, 60.0, 3600.0])
            .map(|(v, unit)| v / unit)
            .sum();
        let sign = match ascii(exif, reference)?.eq_ignore_ascii_case(negative) {
            true => -1.0,
            false => 1.0,
        };
        Some(total * sign)
    };
    let latitude = degrees(Tag::GPSLatitude, Tag::GPSLatitudeRef, "S")?;
    let longitude = degrees(Tag::GPSLongitude, Tag::GPSLongitudeRef, "W")?;
    Some(format!("{latitude:.6}, {longitude:.6}"))
}

fn altitude(exif: &Exif) -> Option<String> {
    let meters = rational(exif, Tag::GPSAltitude)?;
    // 1 なら、海面より下。
    let below = value(exif, Tag::GPSAltitudeRef).and_then(|v| match v {
        Value::Byte(b) => b.first().copied(),
        _ => None,
    }) == Some(1);
    Some(format!("{} m", short(if below { -meters } else { meters })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use exif::Field;
    use exif::experimental::Writer;

    fn exif_of(fields: &[(Tag, Value)]) -> Exif {
        let fields: Vec<_> = fields
            .iter()
            .map(|(tag, value)| Field {
                tag: *tag,
                ifd_num: In::PRIMARY,
                value: value.clone(),
            })
            .collect();
        let mut writer = Writer::new();
        fields.iter().for_each(|f| writer.push_field(f));
        let mut bytes = std::io::Cursor::new(Vec::new());
        writer.write(&mut bytes, false).unwrap();
        Reader::new().read_raw(bytes.into_inner()).unwrap()
    }

    fn text(s: &str) -> Value {
        Value::Ascii(vec![s.as_bytes().to_vec()])
    }

    fn ratio(v: &[(u32, u32)]) -> Value {
        Value::Rational(
            v.iter()
                .map(|&(num, denom)| Rational { num, denom })
                .collect(),
        )
    }

    fn plain(s: &str) -> Text {
        Text::Plain(s.into())
    }

    #[test]
    fn a_photo_is_described() {
        let exif = exif_of(&[
            (Tag::Make, text("NIKON CORPORATION")),
            (Tag::Model, text("NIKON Z 6  ")),
            (Tag::DateTimeOriginal, text("2026:12:23 10:20:30")),
            (Tag::OffsetTimeOriginal, text("+09:00")),
            (Tag::ExposureTime, ratio(&[(10, 2500)])),
            (Tag::FNumber, ratio(&[(28, 10)])),
            (Tag::PhotographicSensitivity, Value::Short(vec![400])),
            (
                Tag::ExposureBiasValue,
                Value::SRational(vec![SRational { num: 1, denom: 3 }]),
            ),
            (Tag::FocalLength, ratio(&[(50, 1)])),
            (Tag::FocalLengthIn35mmFilm, Value::Short(vec![75])),
            (Tag::ExposureProgram, Value::Short(vec![3])),
            (Tag::Flash, Value::Short(vec![16])),
            (Tag::GPSLatitudeRef, text("N")),
            (Tag::GPSLatitude, ratio(&[(35, 1), (30, 1), (0, 1)])),
            (Tag::GPSLongitudeRef, text("W")),
            (Tag::GPSLongitude, ratio(&[(139, 1), (45, 1), (36, 1)])),
            (Tag::GPSAltitudeRef, Value::Byte(vec![1])),
            (Tag::GPSAltitude, ratio(&[(25, 10)])),
        ]);
        assert_eq!(
            rows(&exif),
            [
                ("exif-date", plain("2026-12-23 10:20:30 (+09:00)")),
                ("exif-camera", plain("NIKON Z 6")),
                ("exif-exposure", Text::With("exif-seconds", "1/250".into())),
                ("exif-aperture", plain("f/2.8")),
                ("exif-iso", plain("400")),
                ("exif-bias", plain("+0.3 EV")),
                (
                    "exif-focal",
                    Text::With("exif-focal-both", "50 mm / 75 mm".into())
                ),
                ("exif-program", Text::Key("exif-program-aperture")),
                ("exif-flash", Text::Key("exif-flash-off")),
                ("exif-location", plain("35.500000, -139.760000")),
                ("exif-altitude", plain("-2.5 m")),
            ]
        );
    }

    #[test]
    fn empty_values_are_left_out() {
        let exif = exif_of(&[
            (Tag::Make, text(" ")),
            (Tag::DateTimeOriginal, text("    :  :     :  :  ")),
            (Tag::FNumber, ratio(&[(0, 0)])),
            (Tag::ExposureTime, ratio(&[(0, 1)])),
            (Tag::MeteringMode, Value::Short(vec![0])),
            (Tag::LensModel, text("50mm")),
        ]);
        assert_eq!(rows(&exif), [("exif-lens", plain("50mm"))]);
        assert_eq!(read(Path::new("/none.jpg")), []);
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!([1.0, 2.75, -0.01].map(short), ["1", "2.8", "0"]);
        assert_eq!(
            [0.001, 0.25, 0.5, 30.0].map(exposure),
            ["1/1000", "1/4", "0.5", "30"]
        );
        let camera = |a: &str, b: &str| camera(Some(a.into()), Some(b.into())).unwrap();
        assert_eq!(camera("SONY", "ILCE-7M4"), "SONY ILCE-7M4");
        assert_eq!(camera("Canon", "Canon EOS R6"), "Canon EOS R6");
    }
}
