//! ヘルプ（シート No.102）と、キーとマウスの割り当ての一覧。
//!
//! ヘルプの文章は help/*.md に書き、そこから docs/*.html を作る（下のテスト `pages_are_up_to_date`）。
//! docs の HTML は GitHub Pages で公開でき、実行ファイルにも入れてある。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use egui::{Vec2, vec2};

use crate::app_info::APP_ID;
use crate::command::{self, COMMANDS, Group};
use crate::i18n::{I18n, Language};
use crate::input_dialog::{button_label, command_name, drag_label, trigger_label};
use crate::keymap::{self, Keymap};
use crate::mouse::{self, BUTTONS, Drag, Trigger};
use crate::settings::InputSettings;

/// ダイアログの「？」で開く、ヘルプの中の箇所。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Assoc,
    Jump,
    Slide,
    Bookmarks,
    Transfer,
    Apps,
    Print,
    Save,
    Select,
    New,
    Resize,
    Canvas,
    Rotate,
    Levels,
    Brightness,
    Hue,
    Sharpen,
    Blur,
    SettingsView,
    SettingsBackground,
    SettingsFileName,
    SettingsStatusBar,
    SettingsWindow,
    SettingsMove,
    SettingsList,
    SettingsFiles,
    SettingsEdit,
    SettingsManga,
    SettingsFont,
    SettingsTransfer,
    Keys,
    Mouse,
    MouseOptions,
}

impl Topic {
    /// help/*.md の見出しに付けた目印。
    fn anchor(self) -> &'static str {
        match self {
            Topic::Assoc => "assoc",
            Topic::Jump => "jump",
            Topic::Slide => "slide",
            Topic::Bookmarks => "bookmarks",
            Topic::Transfer => "transfer",
            Topic::Apps => "apps",
            Topic::Print => "print",
            Topic::Save => "save",
            Topic::Select => "select",
            Topic::New => "new",
            Topic::Resize => "resize",
            Topic::Canvas => "canvas",
            Topic::Rotate => "rotate",
            Topic::Levels => "levels",
            Topic::Brightness => "brightness",
            Topic::Hue => "hue",
            Topic::Sharpen => "sharpen",
            Topic::Blur => "blur",
            Topic::SettingsView => "settings-view",
            Topic::SettingsBackground => "settings-background",
            Topic::SettingsFileName => "settings-filename",
            Topic::SettingsStatusBar => "settings-status",
            Topic::SettingsWindow => "settings-window",
            Topic::SettingsMove => "settings-move",
            Topic::SettingsList => "settings-list",
            Topic::SettingsFiles => "settings-files",
            Topic::SettingsEdit => "settings-edit",
            Topic::SettingsManga => "settings-manga",
            Topic::SettingsFont => "settings-font",
            Topic::SettingsTransfer => "settings-transfer",
            Topic::Keys => "keys",
            Topic::Mouse => "mouse",
            Topic::MouseOptions => "mouse-options",
        }
    }
}

fn page(language: Language) -> &'static str {
    match language {
        Language::Ja => include_str!("../docs/ja.html"),
        Language::En => include_str!("../docs/en.html"),
    }
}

/// `topic` の箇所を出すヘルプ。
///
/// ファイルの場所に `#` を付けて開くと、Windows ではブラウザーに渡る前に落ちることがあるので、
/// 移る先をページそのものに書いておく。
fn page_at(language: Language, topic: Option<Topic>) -> String {
    let page = page(language);
    let Some(topic) = topic else {
        return page.to_owned();
    };
    let script = format!(
        "<script>if (!location.hash) location.replace(\"#{}\");</script>\n</body>",
        topic.anchor()
    );
    page.replacen("</body>", &script, 1)
}

/// ヘルプの HTML を書き出して、その場所を返す。`dir` に書けなければ、一時フォルダーに書く。
pub fn write_page(
    language: Language,
    dir: Option<&Path>,
    topic: Option<Topic>,
) -> Result<PathBuf, String> {
    let code = match language {
        Language::Ja => "ja",
        Language::En => "en",
    };
    let name = format!("{APP_ID}-help-{code}.html");
    let write = |path: PathBuf| std::fs::write(&path, page_at(language, topic)).map(|()| path);
    if let Some(path) = dir.and_then(|d| write(d.join(&name)).ok()) {
        return Ok(path);
    }
    write(own_temp_dir()?.join(&name)).map_err(|e| e.to_string())
}

/// 一時フォルダーの中に作った、自分だけのフォルダー。
/// 一時フォルダーはほかの人と共用のことがあるので、もうある名前は使わない。
fn own_temp_dir() -> Result<PathBuf, String> {
    static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
    let mut dir = DIR.lock().unwrap();
    if let Some(dir) = dir.as_ref().filter(|d| d.is_dir()) {
        return Ok(dir.clone());
    }
    let pid = std::process::id();
    for n in 0..100 {
        let new = std::env::temp_dir().join(format!("{APP_ID}-help-{pid}-{n}"));
        match std::fs::create_dir(&new) {
            Ok(()) => return Ok(dir.insert(new).clone()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("no usable name in the temporary folder".to_owned())
}

/// 見出しと、その下の「機能・操作」の組。
type Section = (String, Vec<(String, String)>);

/// 今のキーの割り当て。割り当ての無い機能は入れない。
fn key_sections(settings: &InputSettings, i18n: &I18n) -> Vec<Section> {
    let keymap = Keymap::new(&settings.keys);
    let mut sections = Vec::new();
    for group in Group::ALL {
        let mut rows = Vec::new();
        for c in COMMANDS.iter().filter(|c| c.group == group) {
            let keys = keymap::keys_of(&settings.keys, c).into_iter();
            // ほかの機能に取られたキーは、押しても働かないので出さない。
            let keys = keys.filter(|k| keymap.action(*k) == Some(c.action));
            let keys: Vec<_> = keys.map(|k| k.label()).collect();
            if !keys.is_empty() {
                rows.push((command_name(c, i18n), keys.join(" / ")));
            }
        }
        if !rows.is_empty() {
            sections.push((i18n.tr(group.label()), rows));
        }
    }
    sections
}

/// 今のマウスの割り当て。
fn mouse_sections(settings: &InputSettings, i18n: &I18n) -> Vec<Section> {
    let map = &settings.mouse;
    let mut sections = Vec::new();
    for held in std::iter::once(None).chain(BUTTONS.map(Some)) {
        let mut rows = Vec::new();
        if let Some(b) = held {
            let now = mouse::get(map, &mouse::drag_id(b));
            let mut drags = Drag::ALL.into_iter().filter(|d| d.works_with(b));
            if let Some(d) = drags.find(|d| d.id() == now) {
                rows.push((i18n.tr(drag_label(Some(d))), i18n.tr("input-drag")));
            }
        }
        for t in Trigger::all().filter(|t| held.is_none_or(|h| t.works_with(h))) {
            if let Some(c) = command::by_id(mouse::get(map, &t.id(held))) {
                rows.push((command_name(c, i18n), trigger_label(t, i18n)));
            }
        }
        if !rows.is_empty() {
            let heading = match held {
                None => i18n.tr("help-list-no-button"),
                Some(b) => {
                    let button = i18n.tr(button_label(b));
                    i18n.tr_args("help-list-held", &[("button", &button)])
                }
            };
            sections.push((heading, rows));
        }
    }
    let zoom = (i18n.tr("menu-view-zoom"), i18n.tr("help-list-fixed-zoom"));
    sections.push((i18n.tr("help-list-fixed"), vec![zoom]));
    sections
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Keys,
    Mouse,
}

/// 「キーとマウスの一覧」の画面。
pub struct ListDialog {
    tab: Tab,
}

/// 一覧の画面でしたこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListOutcome {
    Open,
    Close,
    /// 閉じて、割り当てを変える画面を出す。
    ChangeKeys,
    ChangeMouse,
}

const LIST_SIZE: Vec2 = vec2(520.0, 440.0);

impl ListDialog {
    pub fn new() -> Self {
        Self { tab: Tab::Keys }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        settings: &InputSettings,
        i18n: &I18n,
    ) -> ListOutcome {
        let mut open = true;
        let mut outcome = ListOutcome::Open;
        egui::Window::new(i18n.tr("help-list-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .auto_sized()
            .frame(crate::app::dialog_frame(ctx))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(
                ctx,
                crate::app::tabbed_body(|ui| {
                    let tabs = [
                        (Tab::Keys, "input-tab-keys"),
                        (Tab::Mouse, "help-list-mouse"),
                    ];
                    let tabs = tabs.map(|(tab, key)| (tab, i18n.tr(key)));
                    let mut tab = self.tab;
                    crate::settings_dialog::tabbed(ui, &tabs, &mut tab, LIST_SIZE, |ui, tab, _| {
                        let sections = match tab {
                            Tab::Keys => key_sections(settings, i18n),
                            Tab::Mouse => mouse_sections(settings, i18n),
                        };
                        list(ui, &sections);
                    });
                    self.tab = tab;
                    crate::dialog::footer_line(ui, crate::app::DIALOG_TABBED_BOTTOM);
                    ui.horizontal(|ui| {
                        let button = |ui: &mut egui::Ui, key: &str| {
                            crate::dialog::button(ui, true, &i18n.tr(key), "").clicked()
                        };
                        if button(ui, "help-list-change") {
                            outcome = match self.tab {
                                Tab::Keys => ListOutcome::ChangeKeys,
                                Tab::Mouse => ListOutcome::ChangeMouse,
                            };
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if button(ui, "button-close") {
                                outcome = ListOutcome::Close;
                            }
                        });
                    });
                }),
            );
        if open { outcome } else { ListOutcome::Close }
    }
}

fn list(ui: &mut egui::Ui, sections: &[Section]) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            for (heading, rows) in sections {
                crate::settings_dialog::section(ui, heading, |ui| {
                    // 2つの列で、幅をいっぱいに使う。
                    let column = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
                    egui::Grid::new(heading)
                        .num_columns(2)
                        .striped(true)
                        .min_col_width(column)
                        .max_col_width(column)
                        .show(ui, |ui| {
                            for (name, how) in rows {
                                ui.add(egui::Label::new(name).wrap());
                                ui.add(egui::Label::new(how).wrap());
                                ui.end_row();
                            }
                        });
                });
                ui.add_space(8.0);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_info::APP_NAME;

    const STYLE: &str = include_str!("../help/style.css");
    const SCRIPT: &str = include_str!("../help/page.js");
    /// 前に選んだ配色にする。ほかの配色が一瞬見えないよう、ページを描く前に動かす。
    const THEME: &str = r#"try {
  var theme = localStorage.getItem("help-theme");
  if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;
} catch (e) {}
"#;
    const ICON: &str = include_str!("../assets/icon.svg");

    /// 記号を文字参照にして、Markdown や HTML の記号として読まれないようにする。
    fn escape(text: &str) -> String {
        let mut out = String::new();
        for c in text.chars() {
            match c.is_ascii_punctuation() {
                true => out += &format!("&#{};", c as u32),
                false => out.push(c),
            }
        }
        out
    }

    /// 「A / B」と並んだ操作を、1つずつキーの形にする。
    fn keys(how: &str) -> String {
        let keys = how
            .split(" / ")
            .map(|k| format!("<kbd>{}</kbd>", escape(k)));
        keys.collect::<Vec<_>>().join(" ")
    }

    fn table(sections: &[Section], i18n: &I18n) -> String {
        let (name, how) = (i18n.tr("help-table-command"), i18n.tr("help-table-how"));
        let mut out = String::new();
        for (heading, rows) in sections {
            out += &format!(
                "### {heading}\n\n<div class=\"keys\">\n\n| {name} | {how} |\n| --- | --- |\n"
            );
            for (name, how) in rows {
                out += &format!("| {name} | {} |\n", keys(how));
            }
            out += "\n</div>\n\n";
        }
        out
    }

    /// 機能 `id` の、最初のキーとマウスの操作。
    fn default_keys(id: &str, settings: &InputSettings, i18n: &I18n) -> String {
        let c = command::by_id(id).unwrap_or_else(|| panic!("no such command: {id}"));
        let mut how: Vec<_> = keymap::keys_of(&settings.keys, c)
            .into_iter()
            .map(|k| k.label())
            .collect();
        let does = |t: &Trigger| mouse::get(&settings.mouse, &t.id(None)) == id;
        for t in Trigger::all().filter(does) {
            // クリックで動くなら、ダブルクリックは書かない。
            if let Trigger::DoubleClick(b) = t
                && does(&Trigger::Click(b))
            {
                continue;
            }
            how.push(trigger_label(t, i18n));
        }
        assert!(!how.is_empty(), "{id} has no default key");
        keys(&how.join(" / "))
    }

    /// 画面に出る名前などの書き込みを、本当の名前に替える（画面の名前や最初の割り当てを
    /// 変えたときに、ヘルプと食い違わないように）。
    ///
    /// - `{=キー}`：名前だけ（見出しや、表の左の列）
    /// - `{>キー>キー}`：文の中の名前。続けて書くと、メニューをたどる順になる
    /// - `{@機能}`：最初のキーとマウスの操作
    fn labels(text: &str, settings: &InputSettings, i18n: &I18n) -> String {
        let name = |key: &str| {
            let name = i18n.tr_args(key, &[("app", APP_NAME)]);
            assert_ne!(name, key, "no such message");
            name.trim_end_matches(['…', '.', '：', ':']).to_owned()
        };
        let mut parts = text.split('{');
        let mut out = parts.next().unwrap().to_owned();
        for part in parts {
            let (inside, rest) = part.split_once('}').unwrap();
            if let Some(key) = inside.strip_prefix('=') {
                out += &name(key);
            } else if let Some(path) = inside.strip_prefix('>') {
                let names: Vec<_> = path.split('>').map(|k| escape(&name(k))).collect();
                let names = names.join("<i>›</i>");
                out += &format!("<span class=\"ui\">{names}</span>");
            } else if let Some(id) = inside.strip_prefix('@') {
                out += &default_keys(id, settings, i18n);
            } else {
                out += &format!("{{{inside}}}");
            }
            out += rest;
        }
        out
    }

    /// 文章から、1つの HTML を作る。
    fn build(language: Language, code: &str, text: &str) -> String {
        use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

        let i18n = I18n::new(language);
        let settings = InputSettings::default();
        let text = labels(&text.replace("\r\n", "\n"), &settings, &i18n)
            .replace("{app}", APP_NAME)
            .replace("{id}", APP_ID)
            .replace("{zoom}", &keys(&i18n.tr("help-list-fixed-zoom")))
            .replace("{keys}", &table(&key_sections(&settings, &i18n), &i18n))
            .replace("{mouse}", &table(&mouse_sections(&settings, &i18n), &i18n));

        // 目印（`{#…}`）のある見出しを、目次に並べる。小さい見出しは、大きい見出しの中に入れる。
        let mut contents = String::new();
        let mut inside = false;
        let mut nested = false;
        let options = Options::ENABLE_TABLES | Options::ENABLE_HEADING_ATTRIBUTES;
        let events: Vec<_> = Parser::new_ext(&text, options).collect();
        for event in &events {
            match event {
                Event::Start(Tag::Heading {
                    level,
                    id: Some(id),
                    ..
                }) => {
                    let sub = *level != HeadingLevel::H2;
                    contents += match (nested, sub) {
                        (false, true) => "\n<ol>\n",
                        (true, false) => "</li>\n</ol>\n</li>\n",
                        _ if contents.is_empty() => "",
                        _ => "</li>\n",
                    };
                    nested = sub;
                    contents += &format!("<li><a href=\"#{id}\">");
                    inside = true;
                }
                Event::End(TagEnd::Heading(_)) if std::mem::take(&mut inside) => {
                    contents += "</a>";
                }
                Event::Text(t) if inside => contents += t,
                _ => {}
            }
        }
        contents += match nested {
            true => "</li>\n</ol>\n</li>\n",
            false => "</li>\n",
        };
        let mut body = String::new();
        html::push_html(&mut body, events.into_iter());
        let (other, other_name) = match language {
            Language::Ja => ("en", Language::En.native_name()),
            Language::En => ("ja", Language::Ja.native_name()),
        };
        let title = i18n.tr_args("help-page-title", &[("app", APP_NAME)]);
        let style = STYLE.replace("\r\n", "\n");
        let script = SCRIPT.replace("\r\n", "\n");
        let icon = icon();
        let toc = i18n.tr("help-page-contents");
        let [theme, os, light, dark] =
            ["menu-other-theme", "theme-os", "theme-light", "theme-dark"].map(|k| i18n.tr(k));
        // もう一方の言語へは、公開したページでだけ移れる（手元に書き出すのは1つだけのため）。
        format!(
            "<!DOCTYPE html>\n<html lang=\"{code}\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <title>{title}</title>\n<script>\n{THEME}</script>\n<style>\n{style}</style>\n</head>\n<body>\n<header>\n\
             <img class=\"icon\" alt=\"\" src=\"{icon}\">\n<h1>{title}</h1>\n\
             <a class=\"other\" href=\"{other}.html\" lang=\"{other}\" hidden>{other_name}</a>\n\
             </header>\n<nav aria-label=\"{toc}\">\n\
             <label class=\"theme\" hidden>{theme}<select>\n<option value=\"\">{os}</option>\n\
             <option value=\"light\">{light}</option>\n<option value=\"dark\">{dark}</option>\n\
             </select></label>\n<details open>\n<summary>{toc}</summary>\n\
             <ol>\n{contents}</ol>\n</details>\n</nav>\n<main>\n{body}</main>\n\
             <script>\n{script}</script>\n</body>\n</html>\n"
        )
    }

    /// アイコンの絵を、HTML に直接書ける形にする。
    fn icon() -> String {
        let mut svg = ICON.replace("\r\n", "\n");
        while let Some(start) = svg.find("<!--") {
            let end = start + svg[start..].find("-->").unwrap() + 3;
            svg.replace_range(start..end, "");
        }
        let svg = svg.split_whitespace().collect::<Vec<_>>().join(" ");
        let svg = svg.replace("> <", "><").replace('%', "%25");
        let svg = svg.replace('"', "'").replace('#', "%23");
        let svg = svg.replace('<', "%3C").replace('>', "%3E");
        format!("data:image/svg+xml,{svg}")
    }

    /// docs の HTML が、文章や既定の割り当てと合っているか。
    /// 直したときは `UPDATE_HELP=1 cargo test pages_are_up_to_date` で作り直す。
    #[test]
    fn pages_are_up_to_date() {
        let index = include_str!("../help/index.html").replace("{app}", APP_NAME);
        let (ja, en) = (include_str!("../help/ja.md"), include_str!("../help/en.md"));
        for (name, new, old) in [
            ("index", index, include_str!("../docs/index.html")),
            ("ja", build(Language::Ja, "ja", ja), page(Language::Ja)),
            ("en", build(Language::En, "en", en), page(Language::En)),
        ] {
            let new = new.replace("\r\n", "\n");
            if std::env::var_os("UPDATE_HELP").is_some() {
                std::fs::write(format!("docs/{name}.html"), new).unwrap();
            } else {
                assert!(
                    old.replace("\r\n", "\n") == new,
                    "docs/{name}.html is old: run `UPDATE_HELP=1 cargo test pages_are_up_to_date`"
                );
            }
        }
    }

    const TOPICS: [Topic; 33] = [
        Topic::Assoc,
        Topic::Jump,
        Topic::Slide,
        Topic::Bookmarks,
        Topic::Transfer,
        Topic::Apps,
        Topic::Print,
        Topic::Save,
        Topic::Select,
        Topic::New,
        Topic::Resize,
        Topic::Canvas,
        Topic::Rotate,
        Topic::Levels,
        Topic::Brightness,
        Topic::Hue,
        Topic::Sharpen,
        Topic::Blur,
        Topic::SettingsView,
        Topic::SettingsBackground,
        Topic::SettingsFileName,
        Topic::SettingsStatusBar,
        Topic::SettingsWindow,
        Topic::SettingsMove,
        Topic::SettingsList,
        Topic::SettingsFiles,
        Topic::SettingsEdit,
        Topic::SettingsManga,
        Topic::SettingsFont,
        Topic::SettingsTransfer,
        Topic::Keys,
        Topic::Mouse,
        Topic::MouseOptions,
    ];

    #[test]
    fn every_help_button_leads_to_a_heading() {
        let anchors = |language| {
            let page = page(language).split(" id=\"").skip(1);
            let ids = page.map(|s| s.split('"').next().unwrap().to_owned());
            ids.collect::<Vec<_>>()
        };
        let ja = anchors(Language::Ja);
        assert_eq!(ja, anchors(Language::En));
        for topic in TOPICS {
            let id = topic.anchor();
            let count = ja.iter().filter(|a| *a == id).count();
            assert_eq!(count, 1, "{id}");
            for language in Language::ALL {
                assert!(
                    page(language).contains(&format!("<a href=\"#{id}\">")),
                    "{id}"
                );
                assert!(page_at(language, Some(topic)).contains(&format!("\"#{id}\");</script>")));
            }
        }
    }

    #[test]
    fn taken_keys_are_not_listed() {
        let i18n = I18n::new(Language::En);
        let mut settings = InputSettings::default();
        let find = |s: &InputSettings, key: &str| {
            let rows = key_sections(s, &i18n)
                .into_iter()
                .flat_map(|(_, rows)| rows);
            let found = rows.filter(|(_, how)| how.split(" / ").any(|k| k == key));
            found.map(|(name, _)| name).collect::<Vec<_>>()
        };
        assert_eq!(find(&settings, "J"), ["Jump"]);
        settings.keys.insert("reload".into(), vec!["J".into()]);
        assert_eq!(find(&settings, "J"), ["Reload"]);
    }

    #[test]
    fn page_is_written_even_without_a_writable_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_page(Language::En, Some(dir.path()), None).unwrap();
        assert!(path.starts_with(dir.path()) && path.is_file());
        let missing = dir.path().join("none");
        let path = write_page(Language::Ja, Some(&missing), Some(Topic::Print)).unwrap();
        assert!(path.is_file());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
