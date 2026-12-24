//! 設定の検索。探す言葉は、設定の画面を見えない所に1度描いて、出てきた文字から集める。
//! 項目の表を別に持たないので、設定を増やしても、検索に書き足さなくてよい。

use std::sync::{Arc, Mutex, PoisonError};

use egui::accesskit::Role;
use egui::{Color32, Context, Id, Rect, TextStyle, Ui, Vec2, pos2, vec2};

/// 集めるときに使う、見えない画面の高さ。どの画面の中身も収まる大きさにする。
const SCAN_HEIGHT: f32 = 20_000.0;
/// 中心の高さの差がこれより小さいものは、同じ行にあるとみなす。
const SAME_ROW: f32 = 6.0;

/// 画面の1行ぶんの項目。
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub name: String,
    /// 属する見出し。無ければ空。
    pub heading: String,
    /// 名前のほかに探す言葉（選択肢と説明）。
    pub extra: Vec<String>,
    /// 中身の左上から測った場所。
    pub rect: Rect,
}

/// 描いた文字だけでは分からないことを、描く側から伝える印。
enum Mark {
    /// 見出しと、それに属する範囲。
    Section {
        title: String,
        heading: Rect,
        body: Rect,
    },
    /// ポインタを合わせたときに出す説明。
    Hint { text: String, rect: Rect },
    /// 選択肢の一覧（開くまで描かれない）。
    Options { rect: Rect, texts: Vec<String> },
    /// 行が分かれていても、1つの項目。
    Whole(Rect),
    /// 画面の頭の説明。
    Note(Rect),
}

type Marks = Arc<Mutex<Vec<Mark>>>;

fn marks_id() -> Id {
    Id::unique("settings-search-marks")
}

/// 集めているときだけ、印を付ける。
fn mark(ui: &Ui, make: impl FnOnce() -> Mark) {
    if let Some(marks) = ui.data(|d| d.get_temp::<Marks>(marks_id())) {
        let mut marks = marks.lock().unwrap_or_else(PoisonError::into_inner);
        marks.push(make());
    }
}

pub fn mark_section(ui: &Ui, title: &str, heading: Rect, body: Rect) {
    let title = title.to_owned();
    mark(ui, || Mark::Section {
        title,
        heading,
        body,
    });
}

pub fn mark_hint(ui: &Ui, text: &str, rect: Rect) {
    let text = text.to_owned();
    mark(ui, || Mark::Hint { text, rect });
}

pub fn mark_options(ui: &Ui, rect: Rect, texts: impl IntoIterator<Item = String>) {
    mark(ui, || Mark::Options {
        rect,
        texts: texts.into_iter().collect(),
    });
}

/// 何行かに分かれた1つの項目を置く。
pub fn whole(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let rect = ui.scope(add).response.rect;
    mark(ui, || Mark::Whole(rect));
}

/// 画面の頭の説明を置く。
pub fn note(ui: &mut Ui, text: String) {
    let rect = ui.label(text).rect;
    mark(ui, || Mark::Note(rect));
}

/// 画面に出た部品。
struct Widget {
    role: Role,
    text: String,
    rect: Rect,
}

/// 設定の画面を描いて、文字を集める見えない画面。
pub struct Scanner {
    ctx: Context,
    pixels_per_point: f32,
}

impl Scanner {
    /// `like` と同じ文字と見た目にする。場所が、本当に出す画面と合う。
    pub fn new(like: &Context) -> Self {
        let ctx = Context::default();
        ctx.set_fonts(like.fonts(|f| f.definitions().clone()));
        ctx.set_theme(like.theme());
        ctx.set_global_style(like.global_style());
        ctx.enable_accesskit();
        Self {
            ctx,
            pixels_per_point: like.pixels_per_point(),
        }
    }

    /// 中身を1度描く。部品と印の場所は、中身の左上から測る。
    fn draw(
        &self,
        width: f32,
        events: Vec<egui::Event>,
        mut add: impl FnMut(&mut Ui),
    ) -> (Vec<Widget>, Vec<Mark>, Vec2) {
        let marks = Marks::default();
        self.ctx
            .data_mut(|d| d.insert_temp(marks_id(), marks.clone()));
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(width * 2.0, SCAN_HEIGHT),
            )),
            events,
            ..Default::default()
        };
        if let Some(viewport) = input.viewports.get_mut(&input.viewport_id) {
            viewport.native_pixels_per_point = Some(self.pixels_per_point);
        }
        let mut origin = Vec2::ZERO;
        let mut output = self.ctx.run_ui(input, |ui| {
            // 描き直すことがあるので、毎回はじめから集める。
            marks.lock().unwrap_or_else(PoisonError::into_inner).clear();
            origin = ui.cursor().min.to_vec2();
            ui.set_max_width(width);
            add(ui);
        });
        output.textures_delta.clear();
        let nodes = output.platform_output.accesskit_update.map(|u| u.nodes);
        let widgets = nodes.into_iter().flatten().filter_map(|(_, node)| {
            let text = node.label().or(node.value()).unwrap_or_default().trim();
            let b = node.bounds()?;
            Some(Widget {
                role: node.role(),
                text: text.to_owned(),
                rect: Rect::from_min_max(
                    pos2(b.x0 as f32, b.y0 as f32),
                    pos2(b.x1 as f32, b.y1 as f32),
                ),
            })
        });
        let widgets = widgets.collect();
        let marks = std::mem::take(&mut *marks.lock().unwrap_or_else(PoisonError::into_inner));
        (widgets, marks, origin)
    }

    /// 1つの画面の項目と、頭の説明を集める。
    pub fn scan(&self, width: f32, add: impl FnMut(&mut Ui)) -> (Vec<Found>, Vec<String>) {
        let (widgets, marks, origin) = self.draw(width, Vec::new(), add);
        collect(widgets, &marks, -origin)
    }
}

/// 部品を行にまとめて、項目にする。
fn collect(mut widgets: Vec<Widget>, marks: &[Mark], shift: Vec2) -> (Vec<Found>, Vec<String>) {
    let is_heading = |w: &Widget| {
        marks
            .iter()
            .any(|m| matches!(m, Mark::Section { heading, .. } if *heading == w.rect))
    };
    let mut notes = Vec::new();
    widgets.retain(|w| {
        let shown = matches!(
            w.role,
            Role::Label | Role::CheckBox | Role::RadioButton | Role::Button | Role::ComboBox
        );
        let is_note = |m: &Mark| matches!(m, Mark::Note(r) if *r == w.rect);
        if w.role == Role::Label && marks.iter().any(is_note) {
            notes.push(w.text.clone());
            return false;
        }
        shown && !w.text.is_empty() && !is_heading(w)
    });

    // 部品は順不同で来るので、上から、左から順に並べ直す。
    let whole = |w: &Widget| {
        marks.iter().find_map(|m| match m {
            Mark::Whole(r) if r.contains(w.rect.center()) => Some(*r),
            _ => None,
        })
    };
    widgets.sort_by(|a, b| a.rect.center().y.total_cmp(&b.rect.center().y));
    let mut rows: Vec<(f32, Option<Rect>, Vec<Widget>)> = Vec::new();
    for w in widgets {
        let (y, group) = (w.rect.center().y, whole(&w));
        match rows.last_mut() {
            Some((top, g, row))
                if *g == group && (group.is_some() || (y - *top).abs() < SAME_ROW) =>
            {
                row.push(w);
            }
            _ => rows.push((y, group, vec![w])),
        }
    }

    let mut found = Vec::new();
    for (_, group, mut row) in rows {
        if group.is_none() {
            row.sort_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
        }
        let mut items: Vec<(Role, Found)> = Vec::new();
        for w in row {
            match items.last_mut() {
                // 名前のある行の、選択肢など。
                Some((Role::Label, item)) if w.role != Role::Label => {
                    item.extra.push(w.text);
                    item.rect |= w.rect;
                }
                // 「倍率が [400 %] 以上なら…」のように、値をはさんで続く文。
                Some((_, item)) if w.role == Role::Label => {
                    item.name = format!("{} … {}", item.name, w.text);
                    item.rect |= w.rect;
                }
                _ => {
                    let item = Found {
                        name: w.text,
                        heading: String::new(),
                        extra: Vec::new(),
                        rect: w.rect,
                    };
                    items.push((w.role, item));
                }
            }
        }
        found.extend(items.into_iter().map(|(_, item)| item));
    }

    for item in &mut found {
        let center = item.rect.center();
        let mut nearest = f32::INFINITY;
        for m in marks {
            match m {
                Mark::Section { title, body, .. }
                    if body.contains(center) && body.height() < nearest =>
                {
                    nearest = body.height();
                    item.heading.clone_from(title);
                }
                Mark::Hint { text, rect } if rect.contains(center) => item.extra.push(text.clone()),
                Mark::Options { rect, texts } if item.rect.contains(rect.center()) => {
                    item.extra.extend(texts.iter().cloned());
                }
                _ => {}
            }
        }
        item.rect = item.rect.translate(shift);
    }
    (found, notes)
}

/// 見出しのある場所（中身の左上から）。今は出ていない項目の代わりに見せる。
pub fn heading_rect(found: &[Found], heading: &str) -> Option<Rect> {
    let mut rects = found.iter().filter(|f| f.heading == heading);
    let first = rects.next()?.rect;
    Some(rects.fold(first, |all, f| all | f.rect))
}

/// 大文字と小文字、全角と半角、ひらがなとカタカナ、長音（フォルダとフォルダー）、
/// 空白の有無の違いを無くす。
fn fold(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            // 全角の英数字と記号。
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            // カタカナ。
            '\u{30a1}'..='\u{30f6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .filter(|c| !c.is_whitespace() && *c != 'ー')
        .flat_map(char::to_lowercase)
        .collect()
}

/// 探せる1件。`T` は、選んだときに開く場所。
pub struct Entry<T> {
    pub target: T,
    pub name: String,
    pub heading: String,
    /// 画面の名前。
    pub page: String,
    /// 別の画面で開くもの。結果では、後ろにまとめる。
    pub elsewhere: bool,
    /// 名前、見出し、選択肢と説明、画面の名前を、比べやすい形にしたもの。
    keys: [String; 4],
}

impl<T> Entry<T> {
    pub fn new(target: T, name: String, heading: String, extra: &[String], page: &str) -> Self {
        let extra: Vec<String> = extra.iter().map(|s| fold(s)).collect();
        let keys = [fold(&name), fold(&heading), extra.join("\n"), fold(page)];
        Self {
            target,
            name,
            heading,
            page: page.to_owned(),
            elsewhere: false,
            keys,
        }
    }

    /// 開く場所の種類を替える。
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Entry<U> {
        Entry {
            target: f(self.target),
            name: self.name,
            heading: self.heading,
            page: self.page,
            elsewhere: self.elsewhere,
            keys: self.keys,
        }
    }

    /// 合っていれば、合い方の順位（小さいほど上）。空白で区切った言葉は、すべて含むものを探す。
    fn rank(&self, words: &[String]) -> Option<usize> {
        let places = words
            .iter()
            .map(|w| self.keys.iter().position(|k| k.contains(w.as_str())));
        let places: Vec<usize> = places.collect::<Option<_>>()?;
        // 画面の名前にしか合わないなら、その画面の全部が並んでしまうので出さない。
        let best = places.iter().copied().min()?;
        (best < 3).then(|| places.into_iter().max().unwrap_or(best))
    }

    /// どの画面のどこにあるか。
    pub fn place(&self) -> String {
        match self.heading.is_empty() {
            true => self.page.clone(),
            false => format!("{} › {}", self.page, self.heading),
        }
    }
}

/// 探す言葉。無ければ空。
pub fn words(query: &str) -> Vec<String> {
    let words = query.split_whitespace().map(fold);
    words.filter(|w| !w.is_empty()).collect()
}

/// 合うものを、この画面のものを先に、名前に合うものから順に並べる。
pub fn search<'a, T>(entries: &'a [Entry<T>], words: &[String]) -> Vec<&'a Entry<T>> {
    let mut hits: Vec<_> = entries
        .iter()
        .filter_map(|e| Some((e.rank(words)?, e)))
        .collect();
    hits.sort_by_key(|(rank, e)| (e.elsewhere, *rank));
    hits.into_iter().map(|(_, e)| e).collect()
}

/// 見つかった1件の行。1行目に名前、2行目に場所を出す。
pub fn result_row<T>(ui: &mut Ui, entry: &Entry<T>, selected: bool) -> egui::Response {
    let width = ui.available_width();
    let mut job = egui::text::LayoutJob::default();
    let mut line = |text: &str, style: TextStyle, color: Color32| {
        let format = egui::TextFormat::simple(style.resolve(ui.style()), color);
        job.append(text, 0.0, format);
    };
    line(&entry.name, TextStyle::Button, Color32::PLACEHOLDER);
    line("\n", TextStyle::Small, Color32::PLACEHOLDER);
    let weak = ui.visuals().weak_text_color();
    line(&entry.place(), TextStyle::Small, weak);
    // 空の shortcut_text で、文字を左に寄せる。
    let button = egui::Button::selectable(selected, job)
        .shortcut_text("")
        .wrap()
        .min_size(vec2(width, 0.0));
    ui.add(button)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    impl Scanner {
        /// チェックと丸の場所。
        pub fn switches(&self, width: f32, add: impl FnMut(&mut Ui)) -> Vec<(String, Rect)> {
            let (widgets, _, _) = self.draw(width, Vec::new(), add);
            widgets
                .into_iter()
                .filter(|w| matches!(w.role, Role::CheckBox | Role::RadioButton))
                .map(|w| (w.text, w.rect))
                .collect()
        }

        /// 選択肢の一覧のうち、選択肢を伝えていないものの数。
        pub fn silent_boxes(&self, width: f32, add: impl FnMut(&mut Ui)) -> usize {
            let (widgets, marks, _) = self.draw(width, Vec::new(), add);
            let told = |w: &Widget| {
                marks
                    .iter()
                    .any(|m| matches!(m, Mark::Options { rect, .. } if *rect == w.rect))
            };
            widgets
                .iter()
                .filter(|w| w.role == Role::ComboBox && !told(w))
                .count()
        }

        /// `rect` の左端（チェックや丸のある所）を押す。
        pub fn click(&self, width: f32, rect: Rect, mut add: impl FnMut(&mut Ui)) {
            let pos = rect.left_center() + vec2(4.0, 0.0);
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for event in [egui::Event::PointerMoved(pos), button(true), button(false)] {
                self.draw(width, vec![event], &mut add);
            }
        }
    }

    fn entry(name: &str, heading: &str, extra: &str, page: &str) -> Entry<u32> {
        Entry::new(0, name.into(), heading.into(), &[extra.into()], page)
    }

    fn names(entries: &[Entry<u32>], query: &str) -> Vec<String> {
        let hits = search(entries, &words(query));
        hits.into_iter().map(|e| e.name.clone()).collect()
    }

    #[test]
    fn spelling_differences_are_ignored() {
        let list = [entry("OS のフォント", "", "", "フォルダー")];
        for q in ["ＯＳ", "osのふぉんと", "ふぉんと OS", "フォント　フォルダ"] {
            assert_eq!(names(&list, q).len(), 1, "{q}");
        }
        assert!(names(&list, "フォント 色").is_empty());
        // 画面の名前だけに合うものは出さない。
        assert!(names(&list, "フォルダー").is_empty());
        assert!(words(" ー　").is_empty());
    }

    #[test]
    fn names_come_before_headings_and_notes() {
        let list = [
            entry("a", "", "色を選ぶ", "p"),
            entry("b", "色", "", "p"),
            entry("色1", "", "", "p"),
        ];
        assert_eq!(names(&list, "色"), ["色1", "b", "a"]);
        let [a, b, mut c] = list;
        c.elsewhere = true;
        assert_eq!(names(&[a, b, c], "色"), ["b", "a", "色1"]);
    }

    #[test]
    fn rows_become_items() {
        let scanner = Scanner::new(&Context::default());
        let (found, notes) = scanner.scan(400.0, |ui| {
            note(ui, "note".into());
            crate::settings_dialog::section(ui, "head", |ui| {
                crate::settings_dialog::with_hint(ui, "hint", |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut true, "from");
                        ui.label("on");
                    });
                });
                whole(ui, |ui| {
                    ui.label("which");
                    let _ = ui.radio(true, "one");
                });
            });
            ui.horizontal(|ui| {
                let _ = ui.radio(true, "left");
                let _ = ui.radio(false, "right");
            });
        });
        let found: Vec<_> = found
            .iter()
            .map(|f| (f.name.as_str(), f.heading.as_str(), f.extra.join(",")))
            .collect();
        assert_eq!(notes, ["note"]);
        assert_eq!(
            found,
            [
                ("from … on", "head", "hint".to_owned()),
                ("which", "head", "one".to_owned()),
                ("left", "", String::new()),
                ("right", "", String::new()),
            ]
        );
    }
}
