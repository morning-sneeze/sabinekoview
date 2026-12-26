//! 数字の桁数が変わっても、幅が変わらない文字の並び（ステータスバー）。
//!
//! 数字は、決めた桁数の幅の中で右にそろえる。後ろに続く文字も動かない。

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Response, TextStyle, Ui};

/// 幅をそろえる数字の前後と、間に付ける印（表示する文字には使われない）。
const MARK: char = '\u{1}';

/// `value` に、`widest` の桁数の幅を取らせる。[`label`] に渡す文字の中に入れる。
pub fn number(value: impl ToString, widest: impl ToString) -> String {
    let (value, widest) = (value.to_string(), widest.to_string());
    format!("{MARK}{value}{MARK}{widest}{MARK}")
}

/// [`number`] を含む文字を表示する。
pub fn label(ui: &mut Ui, text: &str) -> Response {
    let job = layout(ui, text);
    ui.label(job)
}

fn layout(ui: &Ui, text: &str) -> LayoutJob {
    let font = TextStyle::Body.resolve(ui.style());
    // 色はラベルに任せる。
    let format = TextFormat::simple(font.clone(), Color32::PLACEHOLDER);
    let mut job = LayoutJob::default();
    let mut parts = text.split(MARK);
    loop {
        if let Some(plain) = parts.next().filter(|s| !s.is_empty()) {
            job.append(plain, 0.0, format.clone());
        }
        let (Some(value), Some(widest)) = (parts.next(), parts.next()) else {
            return job;
        };
        let space = reserved_width(ui, &font, widest) - width(ui, &font, value);
        job.append(value, space.max(0.0), format.clone());
    }
}

/// `pattern` と同じ桁数の数字が、どれでも入る幅。数字ごとに幅の違うフォントもある。
fn reserved_width(ui: &Ui, font: &FontId, pattern: &str) -> f32 {
    ui.fonts_mut(|f| {
        let digit = ('0'..='9')
            .map(|c| f.glyph_width(font, c))
            .fold(0.0, f32::max);
        pattern
            .chars()
            .map(|c| match c.is_ascii_digit() {
                true => digit,
                false => f.glyph_width(font, c),
            })
            .sum()
    })
}

fn width(ui: &Ui, font: &FontId, text: &str) -> f32 {
    ui.fonts_mut(|f| text.chars().map(|c| f.glyph_width(font, c)).sum())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::{UserFont, quick_font_definitions};

    #[test]
    fn width_does_not_depend_on_the_digits() {
        let ctx = egui::Context::default();
        ctx.set_fonts(quick_font_definitions(&UserFont::default()).0);
        let mut widths = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            widths = [1, 8, 11, 48, 100, 111, 120]
                .map(|n| layout(ui, &format!("Frame {} / 120", number(n, 120))))
                .map(|job| {
                    assert!(!job.text.contains(MARK));
                    ui.painter().layout_job(job).size().x
                })
                .to_vec();
        });
        output.textures_delta.clear();
        assert!(widths[0] > 0.0);
        assert!(
            widths.iter().all(|w| (w - widths[0]).abs() < 0.5),
            "{widths:?}"
        );
    }
}
