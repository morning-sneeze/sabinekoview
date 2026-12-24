//! しおり：見ているファイルの場所を覚えておき、一覧から戻る（シート No.199）。
//!
//! 設定とは別のファイルに保存する。いくつかのウィンドウで使っても消し合わないよう、
//! 変えるたびに読み直してから書く。

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::SystemTime;

use egui::{Align, Key, Modifiers, Sense, Vec2, vec2};
use serde::{Deserialize, Serialize};

use crate::help::Topic;
use crate::i18n::I18n;
use crate::theme;
use crate::{archive, dialog, history, settings, source};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    /// 一覧に出す名前。
    pub name: String,
    /// ファイルのパス。書庫の中のファイルなら、中のパスも付いている。
    pub path: PathBuf,
}

/// ファイルに書く形。
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    bookmark: Vec<Bookmark>,
}

/// しおりの一覧（新しく付けた順）。
#[derive(Default)]
pub struct Bookmarks {
    file: Option<PathBuf>,
    items: Vec<Bookmark>,
    /// 最後に読んだときの、ファイルの更新日時。
    read_at: Option<SystemTime>,
}

impl Bookmarks {
    /// `file` は、保存するファイル。まだ読まない。
    pub fn new(file: Option<PathBuf>) -> Self {
        Self {
            file,
            ..Self::default()
        }
    }

    pub fn items(&self) -> &[Bookmark] {
        &self.items
    }

    /// ファイルが変わっていたら読み直す（ほかのウィンドウで変えたとき）。
    /// 読めないときは、今の一覧のままにする。
    pub fn refresh(&mut self) {
        let Some(file) = &self.file else { return };
        let modified = file.metadata().and_then(|m| m.modified()).ok();
        if modified != self.read_at
            && let Ok(items) = read(file)
        {
            self.items = items;
            self.read_at = modified;
        }
    }

    /// 読み直して、`change` で変えて、保存する。読めない・書けないときは、何も変えない。
    fn change(&mut self, change: impl FnOnce(&mut Vec<Bookmark>)) -> io::Result<()> {
        let file = self.file.as_ref().ok_or(io::ErrorKind::NotFound)?;
        // 壊れたファイルに上書きすると、しおりがすべて消えるので、そのときは変えない。
        let old = read(file)?;
        let mut items = old.clone();
        change(&mut items);
        if items != old {
            let saved = Saved { bookmark: items };
            let text = toml::to_string_pretty(&saved).map_err(io::Error::other)?;
            settings::replace_file(file, &text)?;
            items = saved.bookmark;
        }
        self.items = items;
        self.read_at = file.metadata().and_then(|m| m.modified()).ok();
        Ok(())
    }

    /// 今のしおり。ほかのウィンドウで変えたものも入る。
    pub fn latest(&self) -> io::Result<Vec<Bookmark>> {
        self.file.as_deref().map_or(Ok(Vec::new()), read)
    }

    /// 後ろに足す。同じ場所のものがもうあれば、足さない。
    pub fn append(&mut self, new: &[Bookmark]) -> io::Result<()> {
        self.change(|items| {
            let absent = absent(items, new);
            items.extend(absent);
        })
    }

    /// 先頭に足す。もうあれば、名前はそのままで先頭に移す。新しく足したら true。
    pub fn add(&mut self, path: &Path, name: String) -> io::Result<bool> {
        let mut added = false;
        self.change(|items| {
            let old = items.iter().position(|b| b.path == path);
            added = old.is_none();
            let item = old.map(|i| items.remove(i)).unwrap_or_else(|| Bookmark {
                name,
                path: path.to_path_buf(),
            });
            items.insert(0, item);
        })?;
        Ok(added)
    }

    pub fn remove(&mut self, path: &Path) -> io::Result<()> {
        self.remove_all(&[path.to_path_buf()])
    }

    pub fn remove_all(&mut self, paths: &[PathBuf]) -> io::Result<()> {
        self.change(|items| items.retain(|b| !paths.contains(&b.path)))
    }

    pub fn set_name(&mut self, path: &Path, name: &str) -> io::Result<()> {
        self.change(|items| {
            for b in items.iter_mut().filter(|b| b.path == path) {
                b.name = name.to_owned();
            }
        })
    }

    /// このアプリで名前や場所を変えたファイルの、しおりを直す。
    pub fn follow(&mut self, old: &Path, new: &Path) -> io::Result<()> {
        if !self.items.iter().any(|b| b.path == old) {
            return Ok(());
        }
        let default_name = history::name(old);
        self.change(|items| {
            // 上書きした先のファイルのしおりは、同じものになるのでまとめる。
            items.retain(|b| b.path != new);
            for b in items.iter_mut().filter(|b| b.path == old) {
                b.path = new.to_path_buf();
                // 自分で付けた名前は変えない。
                if b.name == default_name {
                    b.name = history::name(new);
                }
            }
        })
    }
}

/// `new` のうち、`items` に同じ場所のものが無いもの。`new` の中で重なるものは、はじめの1つだけ。
pub fn absent(items: &[Bookmark], new: &[Bookmark]) -> Vec<Bookmark> {
    let mut seen: HashSet<_> = items.iter().map(|b| &b.path).collect();
    let absent = new.iter().filter(|b| seen.insert(&b.path));
    absent.cloned().collect()
}

fn read(file: &Path) -> io::Result<Vec<Bookmark>> {
    match settings::read_file(file) {
        Ok(text) => {
            let saved: Saved = toml::from_str(&text).map_err(io::Error::other)?;
            Ok(saved.bookmark)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

const LIST_SIZE: Vec2 = vec2(560.0, 300.0);
const ROW_HEIGHT: f32 = 24.0;
const NAME_WIDTH: f32 = 270.0;
/// 選んだ行の右の端の、印のための場所。
const MARK_WIDTH: f32 = 20.0;
const PLACE_CHARS: usize = 40;
const SPACING: f32 = 8.0;

/// しおりの一覧のダイアログ。
pub struct BookmarksDialog {
    selected: usize,
    /// 選んでいるものが見えるように動かす。
    reveal: bool,
    /// 直している名前（直していなければ None）と、欄を出したばかりか。
    rename: Option<(String, bool)>,
    /// ファイルがあるかを、裏で調べた結果。
    found: HashMap<PathBuf, bool>,
    rx: Receiver<(PathBuf, bool)>,
}

pub enum Outcome {
    Open,
    Close,
    /// このファイルを開いて閉じる。
    Go(PathBuf),
    Rename(PathBuf, String),
    Remove(PathBuf),
}

impl BookmarksDialog {
    pub fn new(ctx: &egui::Context, items: &[Bookmark]) -> Self {
        let paths: Vec<_> = items.iter().map(|b| b.path.clone()).collect();
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        // つながっていないネットワークなどでは時間がかかるので、裏で調べる。
        std::thread::spawn(move || {
            for path in paths {
                let found = source::is_on_disk(&path);
                if tx.send((path, found)).is_err() {
                    return; // ダイアログが閉じた。
                }
                ctx.request_repaint();
            }
        });
        Self {
            selected: 0,
            reveal: false,
            rename: None,
            found: HashMap::new(),
            rx,
        }
    }

    /// 名前を直すのをやめる。直していなければ false。
    pub fn cancel_rename(&mut self) -> bool {
        self.rename.take().is_some()
    }

    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n, items: &[Bookmark]) -> Outcome {
        self.found.extend(self.rx.try_iter());
        self.selected = self.selected.min(items.len().saturating_sub(1));
        let mut outcome = Outcome::Open;
        if self.rename.is_none() {
            self.keys(ctx, items, &mut outcome);
        }

        let open = dialog::show(
            ctx,
            i18n,
            i18n.tr("bookmarks-title"),
            Some(Topic::Bookmarks),
            |ui| {
                ui.set_width(LIST_SIZE.x);
                ui.allocate_ui(LIST_SIZE, |ui| {
                    ui.set_min_size(LIST_SIZE);
                    self.list(ui, i18n, items, &mut outcome);
                });
                dialog::footer_line(ui, crate::app::DIALOG_BOTTOM);
                self.bottom(ui, i18n, items, &mut outcome);
            },
        );
        if !open {
            outcome = Outcome::Close;
        }
        outcome
    }

    fn keys(&mut self, ctx: &egui::Context, items: &[Bookmark], outcome: &mut Outcome) {
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let before = self.selected;
        if pressed(Key::ArrowUp) {
            self.selected = self.selected.saturating_sub(1);
        }
        if pressed(Key::ArrowDown) && self.selected + 1 < items.len() {
            self.selected += 1;
        }
        self.reveal |= self.selected != before;
        let Some(item) = items.get(self.selected) else {
            return;
        };
        if pressed(Key::Enter) {
            *outcome = Outcome::Go(item.path.clone());
        } else if pressed(Key::Delete) {
            *outcome = Outcome::Remove(item.path.clone());
        }
    }

    fn list(&mut self, ui: &mut egui::Ui, i18n: &I18n, items: &[Bookmark], outcome: &mut Outcome) {
        if items.is_empty() {
            ui.weak(i18n.tr("bookmarks-empty"));
            return;
        }
        let reveal = std::mem::take(&mut self.reveal);
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show_viewport(ui, |ui, viewport| {
                ui.set_height(ROW_HEIGHT * items.len() as f32);
                let origin = ui.min_rect().min;
                let row = |i: usize| {
                    let at = origin + vec2(0.0, ROW_HEIGHT * i as f32);
                    egui::Rect::from_min_size(at, vec2(ui.available_width(), ROW_HEIGHT))
                };
                if reveal {
                    let animation = egui::style::ScrollAnimation::none();
                    ui.scroll_to_rect_animation(row(self.selected), None, animation);
                }
                let first = (viewport.top() / ROW_HEIGHT) as usize;
                let last = (viewport.bottom() / ROW_HEIGHT).ceil() as usize;
                for (i, item) in items.iter().enumerate().take(last).skip(first) {
                    let rect = row(i);
                    let id = ui.scope_id().with(("bookmark", i));
                    let response = ui.interact(rect, id, Sense::click());
                    // 名前を直している間は、ほかのものを選ばない。
                    if self.rename.is_none() {
                        if response.clicked() {
                            self.selected = i;
                        }
                        if response.double_clicked() {
                            *outcome = Outcome::Go(item.path.clone());
                        }
                    }
                    self.row(ui, i18n, rect, i, item, response);
                }
            });
    }

    fn row(
        &self,
        ui: &egui::Ui,
        i18n: &I18n,
        rect: egui::Rect,
        i: usize,
        item: &Bookmark,
        response: egui::Response,
    ) {
        let visuals = ui.visuals();
        let selected = self.selected == i;
        let radius = visuals.widgets.hovered.corner_radius;
        if selected {
            ui.painter()
                .rect_filled(rect, radius, visuals.selection.bg_fill);
            theme::mark_selected(ui.painter(), rect);
        } else if response.hovered() {
            let fill = visuals.widgets.hovered.weak_bg_fill;
            ui.painter().rect_filled(rect, radius, fill);
        }
        let missing = self.found.get(&item.path) == Some(&false);
        let on_disk = archive::guess_container(&item.path).unwrap_or(&item.path);
        let place = history::shorten(on_disk.parent().unwrap_or(on_disk), PLACE_CHARS);
        let warn = theme::palette().warn;
        let (place, place_color) = match missing {
            true => (i18n.tr("bookmarks-missing"), warn),
            false if selected => (place, visuals.strong_text_color()),
            false => (place, visuals.weak_text_color()),
        };
        let name_color = match (missing, selected) {
            (true, _) => warn,
            (_, true) => visuals.strong_text_color(),
            _ => visuals.text_color(),
        };
        let inner = rect.shrink2(vec2(ui.spacing().button_padding.x.max(6.0), 0.0));
        let (name_rect, mut place_rect) = inner.split_left_right_at_x(inner.left() + NAME_WIDTH);
        let text = |text: &str, color, rect: egui::Rect| {
            let font = egui::TextStyle::Body.resolve(ui.style());
            let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - SPACING);
            let galley = ui.painter().layout_job(job);
            let at = egui::Align2::LEFT_CENTER.align_size_within_rect(galley.size(), rect);
            ui.painter().galley(at.min, galley, color);
        };
        text(&item.name, name_color, name_rect);
        if missing {
            let size = 14.0;
            let center = place_rect.left_center() + vec2(size / 2.0, 0.0);
            theme::warn_mark(ui.painter(), center, size, warn);
            place_rect.min.x += size + 4.0;
        }
        if selected {
            place_rect.max.x -= MARK_WIDTH;
        }
        text(&place, place_color, place_rect);
        response.on_hover_text(item.path.display().to_string());
    }

    fn bottom(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        items: &[Bookmark],
        outcome: &mut Outcome,
    ) {
        let button = |ui: &mut egui::Ui, enabled: bool, key: &str| {
            dialog::button(ui, enabled, &i18n.tr(key), "").clicked()
        };
        let item = items.get(self.selected);
        ui.horizontal(|ui| {
            if let (Some((name, opened)), Some(item)) = (&mut self.rename, item) {
                let edit = egui::TextEdit::singleline(name).desired_width(NAME_WIDTH);
                let edit = ui.add(edit);
                if std::mem::take(opened) {
                    crate::file_dialogs::focus_all(ui.ctx(), edit.id, name);
                }
                let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
                let name = name.trim().to_owned();
                let right = ui.max_rect().right();
                let (ok, cancel) = dialog::align_right(ui, right, |ui| {
                    let ok = button(ui, !name.is_empty(), "button-ok");
                    (ok, button(ui, true, "button-cancel"))
                });
                if (ok || enter) && !name.is_empty() {
                    *outcome = Outcome::Rename(item.path.clone(), name);
                }
                if ok || enter || cancel {
                    self.rename = None;
                }
                return;
            }
            self.rename = None;
            let any = item.is_some();
            let go = button(ui, any, "bookmarks-open");
            let rename = button(ui, any, "bookmarks-rename");
            let remove = button(ui, any, "bookmarks-remove");
            if let Some(item) = item {
                if go {
                    *outcome = Outcome::Go(item.path.clone());
                } else if rename {
                    self.rename = Some((item.name.clone(), true));
                } else if remove {
                    *outcome = Outcome::Remove(item.path.clone());
                }
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if button(ui, true, "button-close") {
                    *outcome = Outcome::Close;
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(b: &Bookmarks) -> Vec<&str> {
        b.items().iter().map(|b| b.name.as_str()).collect()
    }

    #[test]
    fn bookmarks_are_saved() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.toml");
        let mut one = Bookmarks::new(Some(file.clone()));
        let path = |n: &str| dir.path().join(n);
        assert!(one.add(&path("1.png"), "1.png".into()).unwrap());
        // ほかのウィンドウで足したものを、消さない。
        let mut two = Bookmarks::new(Some(file.clone()));
        let page = path("a.zip").join("2.png");
        assert!(two.add(&page, "a.zip › 2.png".into()).unwrap());
        assert!(!one.add(&path("1.png"), "other".into()).unwrap());
        assert_eq!(names(&one), ["1.png", "a.zip › 2.png"]);

        one.set_name(&page, "続き").unwrap();
        one.follow(&path("1.png"), &path("9.png")).unwrap();
        one.follow(&page, &path("8.png")).unwrap();
        assert_eq!(names(&one), ["9.png", "続き"]);
        assert_eq!(one.items()[1].path, path("8.png"));
        one.remove(&path("9.png")).unwrap();
        two.refresh();
        assert_eq!(two.items(), one.items());
        assert_eq!(names(&two), ["続き"]);
    }

    #[test]
    fn appended_bookmarks_do_not_replace_the_old_ones() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Bookmarks::new(Some(dir.path().join("b.toml")));
        b.add(Path::new("/1.png"), "mine".into()).unwrap();
        let item = |name: &str, path: &str| Bookmark {
            name: name.into(),
            path: path.into(),
        };
        let new = [item("other", "/1.png"), item("2", "/2.png")];
        b.append(&[&new[..], &new[..]].concat()).unwrap();
        assert_eq!(names(&b), ["mine", "2"]);
        assert_eq!(b.latest().unwrap(), b.items());
        b.remove_all(&["/2.png".into(), "/3.png".into()]).unwrap();
        assert_eq!(names(&b), ["mine"]);
    }

    #[test]
    fn a_broken_file_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.toml");
        std::fs::write(&file, "bookmark = [").unwrap();
        let mut b = Bookmarks::new(Some(file.clone()));
        b.refresh();
        assert!(b.add(Path::new("/a.png"), "a".into()).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "bookmark = [");
        assert!(b.items().is_empty());
        assert!(
            Bookmarks::new(None)
                .add(Path::new("/a"), "a".into())
                .is_err()
        );
    }
}
