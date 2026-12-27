//! 設定の画面（P キー、メニューの「その他 > 設定」）。
//!
//! 設定の写しを直して、「OK」か「適用」で本物に移す。ウィンドウの位置のように、開いている間も
//! 変わる値を上書きしないよう、移すのはこの画面で扱う項目だけ。

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Key, Modifiers, Rect, Vec2, vec2};

use crate::bookmarks::Bookmark;
use crate::dialog;
use crate::draft;
use crate::fonts;
use crate::help::Topic;
use crate::i18n::I18n;
use crate::input_dialog::{self, InputTarget};
use crate::manga::Heights;
use crate::resample::Method;
use crate::settings::{Corner, EndAction, SameName, Settings, ZoomStepMode};
use crate::settings_search::{self, Entry, Found, Scanner, mark_options};
use crate::settings_transfer::{self, Missing};
use crate::theme;
use crate::view;

/// 画面の中の、項目のまとまり。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    View,
    Background,
    FileName,
    StatusBar,
    Window,
    Move,
    List,
    Files,
    Edit,
    Manga,
    Font,
    Transfer,
}

impl Tab {
    const ALL: [Tab; 12] = [
        Tab::View,
        Tab::Background,
        Tab::FileName,
        Tab::StatusBar,
        Tab::Window,
        Tab::Move,
        Tab::List,
        Tab::Files,
        Tab::Edit,
        Tab::Manga,
        Tab::Font,
        Tab::Transfer,
    ];

    fn key(self) -> &'static str {
        match self {
            Tab::View => "settings-tab-view",
            Tab::Background => "settings-tab-background",
            Tab::FileName => "settings-tab-filename",
            Tab::StatusBar => "settings-tab-status",
            Tab::Window => "settings-tab-window",
            Tab::Move => "settings-tab-move",
            Tab::List => "settings-tab-list",
            Tab::Files => "settings-tab-files",
            Tab::Edit => "settings-tab-edit",
            Tab::Manga => "settings-tab-manga",
            Tab::Font => "settings-tab-font",
            Tab::Transfer => "settings-tab-transfer",
        }
    }

    fn topic(self) -> Topic {
        match self {
            Tab::View => Topic::SettingsView,
            Tab::Background => Topic::SettingsBackground,
            Tab::FileName => Topic::SettingsFileName,
            Tab::StatusBar => Topic::SettingsStatusBar,
            Tab::Window => Topic::SettingsWindow,
            Tab::Move => Topic::SettingsMove,
            Tab::List => Topic::SettingsList,
            Tab::Files => Topic::SettingsFiles,
            Tab::Edit => Topic::SettingsEdit,
            Tab::Manga => Topic::SettingsManga,
            Tab::Font => Topic::SettingsFont,
            Tab::Transfer => Topic::SettingsTransfer,
        }
    }
}

/// 起動時の位置の選び方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartPosition {
    Last,
    Center,
    Custom,
}

/// ボタンを押した結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Outcome {
    /// 直した値を本物に移す。
    pub apply: bool,
    /// 画面を閉じる。
    pub close: bool,
}

/// この画面で扱う項目（フォントファイルは入力欄の文字で持つので別に扱う）。
macro_rules! for_each_field {
    ($m:ident) => {
        $m!(
            font_family,
            zoom_step_mode,
            zoom_step_below,
            zoom_step_above,
            fit_max_enlarge_percent,
            simple_enlarge_from_percent,
            checker_tile,
            checker_size,
            checker_color1,
            checker_color2,
            filename_corner,
            filename_size,
            filename_color,
            filename_background,
            filename_bg_color,
            status_bar.name,
            status_bar.size,
            status_bar.depth,
            status_bar.frame,
            status_bar.order,
            status_bar.sort,
            status_bar.zoom,
            status_bar.format,
            status_bar.file_size,
            status_bar.memory,
            status_bar.modified,
            status_bar.load_time,
            center_window,
            start_custom,
            start_x,
            start_y,
            start_width,
            start_height,
            skip_count,
            end_action,
            end_sound,
            prev_folder_first,
            prev_sibling_first,
            parent_first,
            history_folder_moves,
            save_history,
            open_last_file,
            explorer_order,
            allow_multiple,
            activate_on_handover,
            activate_on_drop,
            leave_when_gone,
            watch_folder,
            list_hidden,
            list_system,
            list_protected,
            files.sort_after_rename,
            files.confirm_delete,
            files.confirm_delete_forever,
            files.use_trash,
            files.next_after_removal,
            files.move_to.same_name,
            files.copy_to.same_name,
            save.confirm_overwrite,
            save.overwrite_dialog,
            save.confirm_unsaved,
            save.ignore_turns,
            save.keep_folder,
            edit.cut_transparent,
            edit.cut_color,
            edit.paste_as_new,
            edit.undo_steps,
            edit.undo_memory,
            manga.rotate_first,
            manga.heights,
            manga.fill_color,
            manga.shrink,
            manga.enlarge,
            manga.reverse_toolbar,
            manga.reverse_jump
        )
    };
}

pub struct SettingsDialog {
    /// 画面で直している値。
    draft: Settings,
    /// 画面に取り込んだときの値。直したかどうかを、これと比べて決める。
    base: Settings,
    tab: Tab,
    font_file: String,
    families: Vec<String>,
    families_rx: Option<Receiver<Vec<String>>>,
    search: Search,
    /// 検索で選んで、目立たせている項目。
    spotlight: Option<Spotlight>,
    transfer: Transfer,
    /// ファイルから読み込んで、まだ反映していない設定。画面を閉じると無くなる。
    import: Option<Import>,
}

/// 読み込んだだけの設定。「適用」か「OK」で反映する。
struct Import {
    settings: Settings,
    /// 一緒に読み込むしおり。
    bookmarks: Vec<Bookmark>,
    /// 読み込む前の画面の値（`draft`、`base`、`font_file`）。
    before: (Settings, Settings, String),
}

/// 設定の書き出しと読み込みの頼み。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferRequest {
    Export,
    Import,
}

/// 書き出しと読み込みの画面の様子。
#[derive(Default)]
struct Transfer {
    request: Option<TransferRequest>,
    result: Option<Result<String, String>>,
    /// 読み込んだ設定にある場所のうち、このPCに無いもの。
    missing: Vec<Missing>,
    missing_rx: Option<Receiver<Vec<Missing>>>,
}

/// 検索で選んだときに開く場所。
#[derive(Clone, Copy)]
enum Target {
    /// この画面の項目。場所は、右の中身の左上から測る。
    Page(Tab, Option<Rect>),
    /// 「キーとマウスの設定」の画面。
    Input(InputTarget),
}

/// 設定の検索。
#[derive(Default)]
struct Search {
    query: String,
    /// 右に結果を出している（選ぶと、言葉を残したまま中身に戻る）。
    open: bool,
    /// 探せるもの。結果を出すたびに集め直す（言語や、選んでいる値で変わる）。
    entries: Vec<Entry<Target>>,
    /// 結果のうち、Enter で開くもの。
    cursor: usize,
    /// 選んだ行を、見える所までスクロールする。
    follow: bool,
    /// 開いてほしい、「キーとマウスの設定」の場所。
    input: Option<InputTarget>,
}

/// 目立たせている項目。
struct Spotlight {
    rect: Rect,
    /// 出し始めた時刻。まだ出していなければ None。
    since: Option<f64>,
}

const LABEL_WIDTH: f32 = 160.0;
const SAME_NAME_WIDTH: f32 = 200.0;
/// 画面の頭の説明と、その下の項目の間。
const NOTE_GAP: f32 = 4.0;
/// 画面のうち、タブとその中身を除いた大きさ（題名、ボタンと余白）。
const DIALOG_FRAME_SIZE: Vec2 = vec2(36.0, 107.0);
const CONTENT_SIZE: Vec2 = vec2(500.0, 480.0);
/// タブの高さ、名前の右の余裕、中身との間。
const TAB_HEIGHT: f32 = 26.0;
const TAB_EXTRA_WIDTH: f32 = 16.0;
const TAB_GAP: f32 = 10.0;
/// 右の中身のまわりの余白。左は縦の線との間。上は、1行目を一覧の1つ目の文字と同じ高さにする。
/// 見出しの下の項目を下げる幅。
const SECTION_INDENT: i8 = 16;
const PAGE_LEFT: f32 = 16.0;
const PAGE_TOP: f32 = 4.0;
const PAGE_RIGHT: f32 = 10.0;
/// 右の中身の、行の間と、1行の最低の高さ。行の送りが、左の一覧とほぼ同じになる。
const PAGE_SPACING: f32 = 7.0;
const PAGE_ROW_HEIGHT: f32 = 22.0;
/// ボタンや丸の線は、決まった場所より少し外にも描かれる。スクロールの端で切れないよう空ける幅。
pub const SCROLL_BLEED: i8 = 2;
/// 検索で選んだ項目を目立たせる時間と、そのうち薄れていく時間（秒）。
const SPOTLIGHT_SECONDS: f64 = 2.4;
const SPOTLIGHT_FADE: f64 = 0.8;
/// 目立たせる地の濃さ。使えない項目の薄い文字も読めるようにする。
const SPOTLIGHT_ALPHA: f32 = 0.7;

impl SettingsDialog {
    pub fn new(settings: &Settings, ctx: &egui::Context) -> Self {
        // OS のフォントの名前は、数百あると時間がかかるので裏で集める。
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(fonts::system_families());
            repaint.request_repaint();
        });
        Self {
            draft: settings.clone(),
            base: settings.clone(),
            tab: Tab::View,
            font_file: path_text(settings.font_file.as_ref()),
            families: Vec::new(),
            families_rx: Some(rx),
            search: Search::default(),
            spotlight: None,
            transfer: Transfer::default(),
            import: None,
        }
    }

    /// 検索のために中身を描く、写しの画面。
    fn copy_for_search(draft: Settings) -> Self {
        Self {
            base: draft.clone(),
            draft,
            tab: Tab::View,
            font_file: String::new(),
            families: Vec::new(),
            families_rx: None,
            search: Search::default(),
            spotlight: None,
            transfer: Transfer::default(),
            import: None,
        }
    }

    /// 1つの画面の中身。
    fn page(&mut self, ui: &mut egui::Ui, i18n: &I18n, tab: Tab, current: &Settings) {
        page_spacing(ui);
        match tab {
            Tab::View => self.view_tab(ui, i18n),
            Tab::Background => self.background_tab(ui, i18n),
            Tab::FileName => self.filename_tab(ui, i18n),
            Tab::StatusBar => self.status_tab(ui, i18n),
            Tab::Window => self.window_tab(ui, i18n, current),
            Tab::Move => self.move_tab(ui, i18n),
            Tab::List => self.list_tab(ui, i18n),
            Tab::Files => self.files_tab(ui, i18n),
            Tab::Edit => self.edit_tab(ui, i18n),
            Tab::Manga => self.manga_tab(ui, i18n),
            Tab::Font => self.font_tab(ui, i18n),
            Tab::Transfer => self.transfer_tab(ui, i18n),
        }
    }

    /// 探せるものを、この画面と「キーとマウスの設定」から集める。
    fn entries(&self, ctx: &egui::Context, i18n: &I18n, current: &Settings) -> Vec<Entry<Target>> {
        let scanner = Scanner::new(ctx);
        let mut entries = Vec::new();
        for tab in Tab::ALL {
            let page = i18n.tr(tab.key());
            let mut copy = Self::copy_for_search(self.draft.clone());
            let (mut found, notes) =
                scanner.scan(CONTENT_SIZE.x, |ui| copy.page(ui, i18n, tab, current));
            if tab == Tab::Manga {
                self.add_hidden_manga_items(&scanner, i18n, current, &mut found);
            }
            let target = Target::Page(tab, None);
            entries.push(Entry::new(
                target,
                page.clone(),
                String::new(),
                &notes,
                &page,
            ));
            entries.extend(found.into_iter().map(|f| {
                let target = Target::Page(tab, Some(f.rect));
                Entry::new(target, f.name, f.heading, &f.extra, &page)
            }));
        }
        let input = input_dialog::entries(&scanner, i18n, &current.input);
        entries.extend(input.into_iter().map(|e| {
            let mut entry = e.map(Target::Input);
            entry.elsewhere = true;
            entry
        }));
        entries
    }

    /// 選んだ合わせ方によって出し入れする項目も、探せるようにする。今は出ていないものは、
    /// 見出しのまとまりを見せる。
    fn add_hidden_manga_items(
        &self,
        scanner: &Scanner,
        i18n: &I18n,
        current: &Settings,
        found: &mut Vec<Found>,
    ) {
        for (heights, _) in Heights::ALL {
            let mut copy = Self::copy_for_search(self.draft.clone());
            copy.draft.manga.heights = heights;
            let (other, _) = scanner.scan(CONTENT_SIZE.x, |ui| {
                copy.page(ui, i18n, Tab::Manga, current);
            });
            for mut item in other {
                let same = |f: &Found| f.name == item.name && f.heading == item.heading;
                if found.iter().any(same) {
                    continue;
                }
                if let Some(rect) = settings_search::heading_rect(found, &item.heading) {
                    item.rect = rect;
                }
                found.push(item);
            }
        }
    }

    /// 検索をやめる。検索していなければ false。
    pub fn cancel_search(&mut self) -> bool {
        let searching = !self.search.query.is_empty();
        self.search.query.clear();
        self.search.open = false;
        searching
    }

    /// 検索で「キーとマウスの設定」の項目を選んだら、その場所。
    pub fn take_input_target(&mut self) -> Option<InputTarget> {
        self.search.input.take()
    }

    /// 左の一覧の上の、検索の欄。
    fn search_box(&mut self, ui: &mut egui::Ui, i18n: &I18n, current: &Settings) {
        let id = ui.scope_id().with("settings-search");
        // 上下のキーは、入力欄より先に取る。
        if self.search.open && ui.memory(|m| m.has_focus(id)) {
            let hits = settings_search::words(&self.search.query);
            let last = settings_search::search(&self.search.entries, &hits)
                .len()
                .saturating_sub(1);
            let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            let before = self.search.cursor;
            if pressed(Key::ArrowDown) {
                self.search.cursor = (before + 1).min(last);
            }
            if pressed(Key::ArrowUp) {
                self.search.cursor = before.saturating_sub(1);
            }
            self.search.follow |= self.search.cursor != before;
        }
        let edit = egui::TextEdit::singleline(&mut self.search.query)
            .id(id)
            .hint_text(i18n.tr("settings-search"))
            .desired_width(f32::INFINITY);
        let response = ui.add(edit);
        let find = egui::KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
        // 「キーとマウスの設定」が手前にあるときは、何もしない。
        let on_top = ui.memory(|m| m.areas().top_layer_id(ui.layer_id().order));
        if on_top == Some(ui.layer_id()) && ui.input_mut(|i| i.consume_shortcut(&find)) {
            response.request_focus();
        }
        let search = &mut self.search;
        if response.changed() {
            search.cursor = 0;
        }
        if response.changed() || response.gained_focus() || response.clicked() {
            let open = !settings_search::words(&search.query).is_empty();
            let opened = open && !search.open;
            search.open = open;
            if opened {
                self.search.entries = self.entries(ui.ctx(), i18n, current);
            }
        }
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if enter && self.search.open {
            let words = settings_search::words(&self.search.query);
            let hits = settings_search::search(&self.search.entries, &words);
            if let Some(target) = hits.get(self.search.cursor).map(|e| e.target) {
                self.go(target);
            }
        }
    }

    /// 検索の結果。
    fn results(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let words = settings_search::words(&self.search.query);
        let hits = settings_search::search(&self.search.entries, &words);
        if hits.is_empty() {
            ui.weak(i18n.tr("settings-search-none"));
            return;
        }
        let follow = std::mem::take(&mut self.search.follow);
        let mut chosen = None;
        for (i, hit) in hits.iter().enumerate() {
            if hit.elsewhere && (i == 0 || !hits[i - 1].elsewhere) {
                if i > 0 {
                    ui.add_space(8.0);
                }
                ui.strong(i18n.tr("input-title"));
            }
            let selected = i == self.search.cursor;
            let response = settings_search::result_row(ui, hit, selected);
            if selected && follow {
                response.scroll_to_me(None);
            }
            if response.clicked() {
                chosen = Some(hit.target);
            }
        }
        if let Some(target) = chosen {
            self.go(target);
        }
    }

    /// 検索で選んだ項目を開く。
    fn go(&mut self, target: Target) {
        match target {
            Target::Page(tab, rect) => {
                self.search.open = false;
                self.tab = tab;
                self.spotlight = rect.map(|rect| Spotlight { rect, since: None });
            }
            // 結果は残しておき、別の画面を手前に出す。
            Target::Input(target) => self.search.input = Some(target),
        }
    }

    /// 読み込んだ設定を画面に入れ、このPCに無いものを裏で調べる。反映は「適用」か「OK」まで待つ。
    pub fn import(&mut self, settings: Settings, bookmarks: Vec<Bookmark>, ctx: &egui::Context) {
        let font_file = path_text(settings.font_file.as_ref());
        let shown = (
            std::mem::replace(&mut self.draft, settings.clone()),
            std::mem::replace(&mut self.base, settings.clone()),
            std::mem::replace(&mut self.font_file, font_file),
        );
        // 続けて読み込んだときも、はじめに読み込む前に戻す。
        let before = self.import.take().map_or(shown, |old| old.before);
        let (tx, rx) = channel();
        let (checked, repaint) = (settings.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(settings_transfer::missing(&checked, fonts::system_families));
            repaint.request_repaint();
        });
        self.import = Some(Import {
            settings,
            bookmarks,
            before,
        });
        self.tab = Tab::Transfer;
        self.spotlight = None;
        self.cancel_search();
        self.transfer = Transfer {
            missing_rx: Some(rx),
            ..Transfer::default()
        };
    }

    /// 読み込んだだけの設定をやめて、画面を読み込む前の値に戻す。
    fn discard_import(&mut self) {
        if let Some(import) = self.import.take() {
            (self.draft, self.base, self.font_file) = import.before;
            self.transfer = Transfer::default();
        }
    }

    /// 読み込んだだけの設定としおり。
    pub fn imported(&self) -> Option<(&Settings, &[Bookmark])> {
        let import = self.import.as_ref()?;
        Some((&import.settings, &import.bookmarks))
    }

    /// 読み込んだ設定を反映したので、元に戻せなくする。
    pub fn finish_import(&mut self) {
        self.import = None;
    }

    /// 書き出しと読み込みのページに、反映できなかった理由を出す。
    pub fn show_import_error(&mut self, error: String) {
        self.go(Target::Page(Tab::Transfer, None));
        self.show_transfer_result(Err(error));
    }

    pub fn show_transfer_result(&mut self, result: Result<String, String>) {
        self.transfer.result = Some(result);
    }

    pub fn take_transfer_request(&mut self) -> Option<TransferRequest> {
        self.transfer.request.take()
    }

    /// 入力欄のフォントファイル。
    fn font_file(&self) -> Option<PathBuf> {
        Some(self.font_file.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    }

    /// 画面を開いている間に、メニューやキーで変わった設定を取り込む。この画面で直していない
    /// 項目だけを、今の値に合わせる（直している項目は、直した値のままにする）。
    fn sync(&mut self, current: &Settings) {
        // 読み込んだ設定は、すべての項目を置き換えるので、今の値に合わせない。
        if self.import.is_some() {
            return;
        }
        macro_rules! sync {
            ($($($f:ident).+),*) => {$(
                draft::follow(
                    &mut self.draft.$($f).+,
                    &mut self.base.$($f).+,
                    &current.$($f).+,
                );
            )*};
        }
        for_each_field!(sync);
        let mut font_file = self.font_file();
        let before = font_file.clone();
        draft::follow(&mut font_file, &mut self.base.font_file, &current.font_file);
        if font_file != before {
            self.font_file = path_text(font_file.as_ref());
        }
    }

    /// 「適用」で変わるものがあるか。
    fn is_changed(&self) -> bool {
        macro_rules! changed {
            ($($($f:ident).+),*) => {
                false $(|| self.draft.$($f).+ != self.base.$($f).+)*
            };
        }
        self.import.is_some() || self.font_file() != self.base.font_file || for_each_field!(changed)
    }

    /// この画面で直した項目だけを `target` に移す。直していない項目は、開いている間に
    /// メニューなどで変わった値を消さないよう、そのままにする。フォントが変わったら true。
    pub fn apply_to(&mut self, target: &mut Settings) -> bool {
        let before = (target.font_file.clone(), target.font_family.clone());
        macro_rules! apply {
            ($($($f:ident).+),*) => {$(
                if self.draft.$($f).+ != self.base.$($f).+ {
                    target.$($f).+ = self.draft.$($f).+.clone();
                    self.base.$($f).+ = self.draft.$($f).+.clone();
                }
            )*};
        }
        for_each_field!(apply);
        let font_file = self.font_file();
        if font_file != self.base.font_file {
            target.font_file = font_file.clone();
            self.base.font_file = font_file;
        }
        before != (target.font_file.clone(), target.font_family.clone())
    }

    /// 画面を出す。`current` は今の設定（ウィンドウの今の位置を入れるのに使う）。
    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n, current: &Settings) -> Outcome {
        self.sync(current);
        if let Some(rx) = &self.families_rx {
            match rx.try_recv() {
                Ok(list) => {
                    self.families = list;
                    self.families_rx = None;
                }
                Err(TryRecvError::Disconnected) => self.families_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let t = |k: &str| i18n.tr(k);

        let mut outcome = Outcome::default();
        let topic = self.tab.topic();
        let open = dialog::show_tabbed(ctx, i18n, t("settings-title"), topic, |ui| {
            let tabs = Tab::ALL.map(|tab| (tab, t(tab.key())));
            let clicked = tabbed_with(
                ui,
                &tabs,
                CONTENT_SIZE,
                self,
                |this, ui| {
                    this.search_box(ui, i18n, current);
                    // 検索の結果を出している間は、一覧のどれも選んでいない見た目にする。
                    (!this.search.open).then_some(this.tab)
                },
                |this, ui, tab, _| match tab {
                    Some(tab) => {
                        let light = this.spotlight.as_mut();
                        let on = light.is_none_or(|light| spotlight(ui, light));
                        if !on {
                            this.spotlight = None;
                        }
                        this.page(ui, i18n, tab, current);
                    }
                    None => this.results(ui, i18n),
                },
            );
            if let Some(tab) = clicked {
                self.tab = tab;
                self.spotlight = None;
                self.cancel_search();
            }
            dialog::footer_line(ui, crate::app::DIALOG_TABBED_BOTTOM);
            outcome = buttons(ui, i18n, self.is_changed());
        });
        if !open {
            outcome.close = true;
        }
        outcome
    }

    fn view_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let d = &mut self.draft;
        // 今の選び方で 100% から何回か押したときの倍率を、説明と一緒にヒントで見せる。
        let (down, up) = zoom_examples(d);
        let zoom_hint = [
            t("settings-zoom-step-note"),
            i18n.tr_args("settings-zoom-step-example-in", &[("steps", &up)]),
            i18n.tr_args("settings-zoom-step-example-out", &[("steps", &down)]),
        ]
        .join("\n");
        with_hint(ui, &zoom_hint, |ui| {
            section(ui, &t("settings-zoom-step"), |ui| {
                ui.radio_value(
                    &mut d.zoom_step_mode,
                    ZoomStepMode::Table,
                    t("settings-zoom-step-table"),
                );
                ui.radio_value(
                    &mut d.zoom_step_mode,
                    ZoomStepMode::Fixed,
                    t("settings-zoom-step-fixed"),
                );
                ui.add_enabled_ui(d.zoom_step_mode == ZoomStepMode::Fixed, |ui| {
                    ui.indent("zoom-step", |ui| {
                        row(ui, &t("settings-zoom-step-below"), |ui| {
                            ui.add(percent(&mut d.zoom_step_below, 1..=100));
                        });
                        row(ui, &t("settings-zoom-step-above"), |ui| {
                            ui.add(percent(&mut d.zoom_step_above, 1..=1000));
                        });
                    });
                });
            });
        });
        ui.add_space(8.0);
        section(ui, &t("settings-fit-window"), |ui| {
            let mut limit = d.fit_max_enlarge_percent > 0;
            with_hint(ui, &t("settings-fit-max-enlarge-note"), |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .checkbox(&mut limit, t("settings-fit-max-enlarge"))
                        .changed()
                    {
                        d.fit_max_enlarge_percent = if limit { 200 } else { 0 };
                    }
                    limited_percent(ui, limit, &mut d.fit_max_enlarge_percent, 100..=3200);
                    ui.label(t("settings-fit-max-enlarge-after"));
                });
            });
        });
        ui.add_space(8.0);
        section(ui, &t("settings-enlarge"), |ui| {
            let mut simple = d.simple_enlarge_from_percent > 0;
            with_hint(ui, &t("settings-simple-enlarge-note"), |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .checkbox(&mut simple, t("settings-simple-enlarge-from"))
                        .changed()
                    {
                        d.simple_enlarge_from_percent = if simple { 400 } else { 0 };
                    }
                    limited_percent(ui, simple, &mut d.simple_enlarge_from_percent, 100..=3200);
                    ui.label(t("settings-simple-enlarge-from-after"));
                });
            });
        });
    }

    fn background_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let d = &mut self.draft;
        settings_search::note(ui, t("settings-background-note"));
        ui.add_space(NOTE_GAP);
        ui.checkbox(&mut d.checker_tile, t("settings-checker-tile"));
        ui.add_enabled_ui(d.checker_tile, |ui| {
            row(ui, &t("settings-checker-size"), |ui| {
                steady(
                    ui,
                    "256.0 px",
                    egui::DragValue::new(&mut d.checker_size)
                        .range(1.0..=256.0)
                        .speed(0.5)
                        .suffix(" px"),
                );
            });
        });
        row(ui, &t("settings-checker-color1"), |ui| {
            theme::color_button(ui, &mut d.checker_color1);
        });
        ui.add_enabled_ui(d.checker_tile, |ui| {
            row(ui, &t("settings-checker-color2"), |ui| {
                theme::color_button(ui, &mut d.checker_color2);
            });
        });
        ui.add_space(8.0);
        if ui.button(t("settings-reset")).clicked() {
            let def = Settings::default();
            d.checker_tile = def.checker_tile;
            d.checker_size = def.checker_size;
            d.checker_color1 = def.checker_color1;
            d.checker_color2 = def.checker_color2;
        }
    }

    fn filename_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let d = &mut self.draft;
        settings_search::note(ui, t("settings-filename-note"));
        ui.add_space(NOTE_GAP);
        row(ui, &t("settings-filename-corner"), |ui| {
            let corners = [
                Corner::TopLeft,
                Corner::TopRight,
                Corner::BottomLeft,
                Corner::BottomRight,
            ];
            let shown = egui::ComboBox::from_id_salt("filename-corner")
                .selected_text(t(corner_key(d.filename_corner)))
                .show_ui(ui, |ui| {
                    for c in corners {
                        ui.selectable_value(&mut d.filename_corner, c, t(corner_key(c)));
                    }
                });
            let texts = corners.map(|c| t(corner_key(c)));
            mark_options(ui, shown.response.rect, texts);
        });
        row(ui, &t("settings-filename-size"), |ui| {
            steady(
                ui,
                "96.0 px",
                egui::DragValue::new(&mut d.filename_size)
                    .range(6.0..=96.0)
                    .speed(0.5)
                    .suffix(" px"),
            );
        });
        row(ui, &t("settings-filename-color"), |ui| {
            theme::color_button(ui, &mut d.filename_color);
        });
        ui.checkbox(
            &mut d.filename_background,
            t("settings-filename-background"),
        );
        ui.add_enabled_ui(d.filename_background, |ui| {
            ui.indent("filename-background", |ui| {
                sub_row(ui, &t("settings-filename-bg-color"), |ui| {
                    let button = ui.color_edit_button_srgba_unmultiplied(&mut d.filename_bg_color);
                    theme::frame_color(ui, &button);
                });
            });
        });
        ui.add_space(8.0);
        if ui.button(t("settings-reset")).clicked() {
            let def = Settings::default();
            d.filename_corner = def.filename_corner;
            d.filename_size = def.filename_size;
            d.filename_color = def.filename_color;
            d.filename_background = def.filename_background;
            d.filename_bg_color = def.filename_bg_color;
        }
    }

    fn status_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        settings_search::note(ui, i18n.tr("settings-status-note"));
        ui.add_space(NOTE_GAP);
        for (on, key) in self.draft.status_bar.items() {
            ui.checkbox(on, i18n.tr(key));
        }
        ui.add_space(8.0);
        if ui.button(i18n.tr("settings-reset")).clicked() {
            self.draft.status_bar = Settings::default().status_bar;
        }
    }

    fn window_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n, current: &Settings) {
        let t = |k: &str| i18n.tr(k);
        let d = &mut self.draft;
        let note = t("settings-start-note");
        with_hint(ui, &note, |ui| {
            section(ui, &t("settings-start-position"), |ui| {
                let mut pos = if d.start_custom {
                    StartPosition::Custom
                } else if d.center_window {
                    StartPosition::Center
                } else {
                    StartPosition::Last
                };
                let before = pos;
                ui.radio_value(&mut pos, StartPosition::Last, t("settings-start-last"));
                ui.radio_value(&mut pos, StartPosition::Center, t("settings-start-center"));
                ui.radio_value(&mut pos, StartPosition::Custom, t("settings-start-custom"));
                if pos != before {
                    d.start_custom = pos == StartPosition::Custom;
                    d.center_window = pos == StartPosition::Center;
                }
                ui.add_enabled_ui(d.start_custom, |ui| {
                    ui.indent("start-custom", |ui| {
                        sub_row(ui, &t("settings-start-xy"), |ui| {
                            steady(
                                ui,
                                "X -99999",
                                egui::DragValue::new(&mut d.start_x).speed(1.0).prefix("X "),
                            );
                            steady(
                                ui,
                                "Y -99999",
                                egui::DragValue::new(&mut d.start_y).speed(1.0).prefix("Y "),
                            );
                        });
                        sub_row(ui, &t("settings-start-size"), |ui| {
                            steady(
                                ui,
                                "W 16384",
                                egui::DragValue::new(&mut d.start_width)
                                    .range(200.0..=16384.0)
                                    .speed(1.0)
                                    .prefix("W "),
                            );
                            steady(
                                ui,
                                "H 16384",
                                egui::DragValue::new(&mut d.start_height)
                                    .range(150.0..=16384.0)
                                    .speed(1.0)
                                    .prefix("H "),
                            );
                        });
                        if ui.button(t("settings-start-use-current")).clicked() {
                            d.start_x = current.window_x.unwrap_or(d.start_x).round();
                            d.start_y = current.window_y.unwrap_or(d.start_y).round();
                            d.start_width = current.window_width.round();
                            d.start_height = current.window_height.round();
                        }
                    });
                });
            });
        });
        ui.add_space(8.0);
        section(ui, &t("settings-instances"), |ui| {
            let mut single = !d.allow_multiple;
            if ui
                .checkbox(&mut single, t("settings-single-instance"))
                .changed()
            {
                d.allow_multiple = !single;
            }
            ui.add_enabled_ui(single, |ui| {
                ui.indent("instances", |ui| {
                    ui.checkbox(
                        &mut d.activate_on_handover,
                        t("settings-activate-on-handover"),
                    );
                });
            });
            ui.checkbox(&mut d.activate_on_drop, t("settings-activate-on-drop"));
        });
    }

    fn move_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let d = &mut self.draft;
        with_hint(ui, &t("settings-skip-note"), |ui| {
            row(ui, &t("settings-skip-count"), |ui| {
                steady(
                    ui,
                    "9999",
                    egui::DragValue::new(&mut d.skip_count)
                        .range(1..=9999)
                        .speed(0.1),
                );
            });
        });
        ui.add_space(8.0);
        section(ui, &t("settings-end"), |ui| {
            for (action, key) in EndAction::ALL {
                ui.radio_value(&mut d.end_action, action, t(key));
            }
            ui.checkbox(&mut d.end_sound, t("settings-end-sound"));
        });
        ui.add_space(8.0);
        section(ui, &t("settings-folder-first"), |ui| {
            ui.checkbox(&mut d.prev_folder_first, t("settings-prev-folder-first"))
                .on_hover_text(t("menu-list-folder-note"));
            ui.checkbox(&mut d.prev_sibling_first, t("settings-prev-sibling-first"))
                .on_hover_text(t("menu-list-sibling-note"));
            ui.checkbox(&mut d.parent_first, t("settings-parent-first"));
        });
    }

    fn list_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let d = &mut self.draft;
        if cfg!(windows) {
            with_hint(ui, &t("settings-explorer-order-note"), |ui| {
                ui.checkbox(&mut d.explorer_order, t("settings-explorer-order"));
            });
        }
        with_hint(ui, &t("settings-watch-note"), |ui| {
            ui.checkbox(&mut d.watch_folder, t("settings-watch"));
        });
        ui.add_space(8.0);
        section(ui, &t("settings-gone"), |ui| {
            ui.radio_value(&mut d.leave_when_gone, false, t("settings-gone-keep"));
            ui.radio_value(&mut d.leave_when_gone, true, t("settings-gone-next"));
        });
        ui.add_space(8.0);
        section(ui, &t("settings-list-include"), |ui| {
            ui.checkbox(&mut d.list_hidden, t("settings-list-hidden"));
            // この2つの属性は Windows にだけある。
            if cfg!(windows) {
                ui.checkbox(&mut d.list_system, t("settings-list-system"));
                ui.checkbox(&mut d.list_protected, t("settings-list-protected"));
            }
        });
        ui.add_space(8.0);
        section(ui, &t("settings-history"), |ui| {
            ui.checkbox(&mut d.open_last_file, t("settings-open-last-file"));
            ui.checkbox(&mut d.save_history, t("settings-save-history"));
            ui.checkbox(
                &mut d.history_folder_moves,
                t("settings-history-folder-moves"),
            );
        });
    }

    fn files_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let f = &mut self.draft.files;
        section(ui, &t("settings-files-delete"), |ui| {
            with_hint(ui, &t("settings-files-delete-note"), |ui| {
                ui.radio_value(&mut f.use_trash, true, t("settings-files-delete-trash"));
                ui.radio_value(&mut f.use_trash, false, t("settings-files-delete-forever"));
            });
        });
        ui.add_space(8.0);
        section(ui, &t("settings-files-confirm"), |ui| {
            ui.checkbox(&mut f.confirm_delete, t("settings-files-confirm-trash"));
            ui.checkbox(
                &mut f.confirm_delete_forever,
                t("settings-files-confirm-delete"),
            );
        });
        ui.add_space(8.0);
        section(ui, &t("settings-files-same-name"), |ui| {
            section_row(ui, &t("settings-files-same-name-move"), |ui| {
                same_name_box(ui, i18n, "same-name-move", &mut f.move_to.same_name);
            });
            section_row(ui, &t("settings-files-same-name-copy"), |ui| {
                same_name_box(ui, i18n, "same-name-copy", &mut f.copy_to.same_name);
            });
        });
        ui.add_space(8.0);
        section(ui, &t("settings-files-after"), |ui| {
            ui.checkbox(
                &mut f.next_after_removal,
                t("settings-files-next-after-removal"),
            );
            with_hint(ui, &t("settings-files-sort-after-rename-note"), |ui| {
                ui.checkbox(
                    &mut f.sort_after_rename,
                    t("settings-files-sort-after-rename"),
                );
            });
        });
    }

    fn edit_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let s = &mut self.draft.save;
        section(ui, &t("menu-file-save"), |ui| {
            ui.checkbox(&mut s.confirm_overwrite, t("settings-save-confirm"));
            with_hint(ui, &t("settings-save-dialog-note"), |ui| {
                ui.checkbox(&mut s.overwrite_dialog, t("settings-save-dialog"));
            });
        });
        ui.add_space(8.0);
        section(ui, t("menu-file-save-as").trim_end_matches('…'), |ui| {
            with_hint(ui, &t("settings-save-keep-folder-note"), |ui| {
                ui.checkbox(&mut s.keep_folder, t("settings-save-keep-folder"));
            });
        });
        ui.add_space(8.0);
        section(ui, &t("settings-unsaved"), |ui| {
            ui.checkbox(&mut s.confirm_unsaved, t("settings-unsaved-confirm"));
            ui.add_enabled_ui(s.confirm_unsaved, |ui| {
                ui.indent("ignore-turns", |ui| {
                    ui.checkbox(&mut s.ignore_turns, t("settings-unsaved-ignore-turns"));
                });
            });
        });
        ui.add_space(8.0);
        let e = &mut self.draft.edit;
        section(ui, &t("settings-cut"), |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut e.cut_transparent, true, t("settings-cut-transparent"));
                ui.radio_value(&mut e.cut_transparent, false, t("settings-cut-fill"));
                theme::color_button(ui, &mut e.cut_color);
            });
        });
        ui.add_space(8.0);
        section(ui, &t("menu-edit-paste"), |ui| {
            with_hint(ui, &t("settings-paste-new-note"), |ui| {
                ui.checkbox(&mut e.paste_as_new, t("settings-paste-new"));
            });
        });
        ui.add_space(8.0);
        with_hint(ui, &t("settings-undo-note"), |ui| {
            section(ui, &t("menu-edit-undo"), |ui| {
                row(ui, &t("settings-undo-steps"), |ui| {
                    steady(
                        ui,
                        "1000",
                        egui::DragValue::new(&mut e.undo_steps)
                            .range(0..=1000)
                            .speed(0.1),
                    );
                });
                row(ui, &t("settings-undo-memory"), |ui| {
                    let memory = egui::DragValue::new(&mut e.undo_memory);
                    steady(
                        ui,
                        "65536 MB",
                        memory.range(0..=65_536).speed(4.0).suffix(" MB"),
                    );
                });
            });
        });
    }

    fn manga_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let m = &mut self.draft.manga;
        section(ui, &t("settings-manga-join"), |ui| {
            with_hint(ui, &t("settings-manga-rotate-first-note"), |ui| {
                ui.checkbox(&mut m.rotate_first, t("settings-manga-rotate-first"));
            });
        });
        ui.add_space(8.0);
        section(ui, &t("settings-manga-heights"), |ui| {
            for (heights, key) in Heights::ALL {
                ui.radio_value(&mut m.heights, heights, t(key));
            }
            // 選んだ合わせ方で使うものだけを出す。
            ui.indent("manga-heights", |ui| match m.heights {
                Heights::Fill => sub_row(ui, &t("settings-manga-fill-color"), |ui| {
                    let mut same = m.fill_color.is_none();
                    let canvas = theme::palette().canvas;
                    let mut color = m.fill_color.unwrap_or([canvas.r(), canvas.g(), canvas.b()]);
                    ui.checkbox(&mut same, t("settings-manga-fill-same"));
                    ui.add_enabled_ui(!same, |ui| theme::color_button(ui, &mut color));
                    m.fill_color = (!same).then_some(color);
                }),
                Heights::Smaller => sub_row(ui, &t("settings-manga-shrink"), |ui| {
                    method_box(ui, "manga-shrink", &mut m.shrink);
                }),
                Heights::Larger => sub_row(ui, &t("settings-manga-enlarge"), |ui| {
                    method_box(ui, "manga-enlarge", &mut m.enlarge);
                }),
            });
        });
        ui.add_space(8.0);
        section(ui, &t("settings-manga-reversed"), |ui| {
            ui.checkbox(&mut m.reverse_toolbar, t("settings-manga-reverse-toolbar"));
            ui.checkbox(&mut m.reverse_jump, t("settings-manga-reverse-jump"));
        });
    }

    fn font_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let auto = t("settings-font-auto");
        settings_search::note(ui, t("settings-font-note"));
        ui.add_space(NOTE_GAP);
        row(ui, &t("settings-font-family"), |ui| {
            let d = &mut self.draft;
            let selected = d.font_family.clone().unwrap_or_else(|| auto.clone());
            // 選択肢はフォントの名前なので、検索には入れない。
            let shown = egui::ComboBox::from_id_salt("font-family")
                .selected_text(selected)
                .width(240.0)
                .height(320.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut d.font_family, None, auto.clone());
                    if self.families_rx.is_some() {
                        ui.spinner();
                    }
                    for name in &self.families {
                        ui.selectable_value(&mut d.font_family, Some(name.clone()), name);
                    }
                });
            mark_options(ui, shown.response.rect, [auto]);
        });
        with_hint(ui, &t("settings-font-file-note"), |ui| {
            row(ui, &t("settings-font-file"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.font_file).desired_width(240.0));
            });
        });
    }

    fn transfer_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let mut request = None;
        let mut restored = false;
        section(ui, &t("settings-export"), |ui| {
            ui.label(t("settings-export-note"));
            if ui.button(t("settings-export-button")).clicked() {
                request = Some(TransferRequest::Export);
            }
        });
        ui.add_space(8.0);
        section(ui, &t("settings-import"), |ui| {
            ui.label(t("settings-import-note"));
            ui.horizontal(|ui| {
                if ui.button(t("settings-import-button")).clicked() {
                    request = Some(TransferRequest::Import);
                }
                let restore = egui::Button::new(t("settings-restore-button"));
                with_hint(ui, &t("settings-restore-note"), |ui| {
                    restored = ui.add_enabled(self.import.is_some(), restore).clicked();
                });
            });
        });
        if restored {
            self.discard_import();
            self.show_transfer_result(Ok(t("settings-restored")));
        }
        let transfer = &mut self.transfer;
        if request.is_some() {
            *transfer = Transfer {
                request,
                ..Transfer::default()
            };
        }
        if let Some(rx) = &transfer.missing_rx
            && let Ok(missing) = rx.try_recv()
        {
            transfer.missing = missing;
            transfer.missing_rx = None;
        }
        let Some(result) = &transfer.result else {
            return;
        };
        ui.add_space(8.0);
        match result {
            Ok(text) => ui.label(text),
            Err(text) => ui.colored_label(theme::palette().warn, text),
        };
        if !transfer.missing.is_empty() {
            ui.add_space(8.0);
            ui.colored_label(theme::palette().warn, t("settings-transfer-missing"));
            for missing in &transfer.missing {
                ui.label(missing_text(missing, i18n));
            }
        }
    }
}

/// このPCに無いものの1行。
fn missing_text(missing: &Missing, i18n: &I18n) -> String {
    let (key, what) = match missing {
        Missing::FontFile(path) => ("settings-font-file", path.clone()),
        Missing::FontFamily(name) => ("settings-font-family", name.clone()),
        Missing::App { name, program } => ("settings-transfer-app", format!("{name}（{program}）")),
        Missing::Folder(path) => ("settings-transfer-folder", path.clone()),
    };
    let label = i18n.tr(key);
    i18n.tr_args(
        "settings-transfer-missing-item",
        &[("label", &label), ("what", &what)],
    )
}

/// 行き先に同じ名前のファイルがあるときに、どうするかを選ぶ欄。
pub fn same_name_box(ui: &mut egui::Ui, i18n: &I18n, id: &str, value: &mut SameName) {
    let shown = egui::ComboBox::from_id_salt(id)
        .selected_text(i18n.tr(value.key()))
        .width(SAME_NAME_WIDTH)
        .show_ui(ui, |ui| {
            for s in SameName::ALL {
                let text = i18n.tr(s.key());
                let choice = ui.selectable_value(value, s, text);
                if s == SameName::Rename {
                    choice.on_hover_text(i18n.tr("same-name-rename-tip"));
                }
            }
        });
    let texts = SameName::ALL.map(|s| i18n.tr(s.key()));
    mark_options(ui, shown.response.rect, texts);
}

/// 拡大縮小の方式を選ぶ欄。
pub fn method_box(ui: &mut egui::Ui, id: &str, method: &mut Method) {
    let shown = egui::ComboBox::from_id_salt(id)
        .selected_text(method.label())
        .show_ui(ui, |ui| {
            for m in Method::ALL {
                ui.selectable_value(method, m, m.label());
            }
        });
    let texts = Method::ALL.map(|m| m.label().to_string());
    mark_options(ui, shown.response.rect, texts);
}

/// 100% から縮小・拡大を3回ずつ押したときの倍率（例として見せる）。
fn zoom_examples(s: &Settings) -> (String, String) {
    let step = |z: f32, up: bool| match s.zoom_step_mode {
        ZoomStepMode::Table => view::zoom_step(z, up),
        ZoomStepMode::Fixed => view::zoom_step_fixed(z, up, s.zoom_step_below, s.zoom_step_above),
    };
    let walk = |up: bool| {
        let mut z = 1.0;
        let mut out = vec!["100%".to_owned()];
        for _ in 0..3 {
            let next = step(z, up);
            if (next - z).abs() < 1e-6 {
                break;
            }
            z = next;
            out.push(format!("{}%", (z * 100.0).round()));
        }
        out.join(" → ")
    };
    (walk(false), walk(true))
}

fn path_text(path: Option<&PathBuf>) -> String {
    path.map(|p| p.display().to_string()).unwrap_or_default()
}

fn corner_key(c: Corner) -> &'static str {
    match c {
        Corner::TopLeft => "settings-corner-top-left",
        Corner::TopRight => "settings-corner-top-right",
        Corner::BottomLeft => "settings-corner-bottom-left",
        Corner::BottomRight => "settings-corner-bottom-right",
    }
}

/// まとまりの上にポインタを合わせたときに、説明をヒントとして浮かべる（画面には並べない）。
/// 使えなくなっている項目の上でも出す。
pub fn with_hint<R>(ui: &mut egui::Ui, hint: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let inner = ui.scope(add);
    settings_search::mark_hint(ui, hint, inner.response.rect);
    let id = inner.response.id.with("hint");
    ui.interact(inner.response.rect, id, egui::Sense::hover())
        .on_hover_text(hint)
        .on_disabled_hover_text(hint);
    inner.inner
}

/// 左に縦に並べたタブと、右に選んだタブの中身。中身の大きさは、項目の数や文字の長さによらず、
/// いつも `size` にする（ウィンドウが小さければ、それに収める）。収まらない分はスクロールする。
/// `add` には、中身の実際の高さを渡す。タブを選び直したら true。
pub fn tabbed<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    tabs: &[(T, String)],
    current: &mut T,
    size: Vec2,
    add: impl FnOnce(&mut egui::Ui, T, f32),
) -> bool {
    let before = *current;
    // 一覧で選んだタブの中身を、同じ回のうちに出す。
    let page = |_: &mut (), ui: &mut egui::Ui, tab: Option<T>, height: f32| {
        if let Some(tab) = tab {
            add(ui, tab, height);
        }
    };
    let clicked = tabbed_with(ui, tabs, size, &mut (), |_, _| Some(before), page);
    *current = clicked.unwrap_or(before);
    *current != before
}

/// [`tabbed`] と同じで、一覧の上に `top` を置く。`top` は選んでいるタブを返す。None なら、右には
/// タブのものでない中身を出す。押したタブを返す。`state` は両方に渡す。
fn tabbed_with<T: Copy + PartialEq, S>(
    ui: &mut egui::Ui,
    tabs: &[(T, String)],
    size: Vec2,
    state: &mut S,
    top: impl FnOnce(&mut S, &mut egui::Ui) -> Option<T>,
    add: impl FnOnce(&mut S, &mut egui::Ui, Option<T>, f32),
) -> Option<T> {
    // 一番長い名前が入る幅にする。
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text_width = |text: &String| {
        let painter = ui.painter();
        let galley = painter.layout_no_wrap(text.clone(), font.clone(), egui::Color32::WHITE);
        galley.size().x
    };
    let kept: Option<Vec<String>> = ui.data(|d| d.get_temp(kept_names_id(ui)));
    let names = tabs.iter().map(|(_, s)| s).chain(kept.iter().flatten());
    let widest = names.map(text_width).fold(0.0, f32::max);
    let side = (widest + ui.spacing().button_padding.x * 2.0 + TAB_EXTRA_WIDTH).ceil();
    let room = ui.ctx().content_rect().size() - DIALOG_FRAME_SIZE;
    let beside = side + TAB_GAP + PAGE_LEFT + PAGE_RIGHT;
    let width = size.x.min(room.x - beside).max(100.0);
    let height = size.y.min(room.y - PAGE_TOP).max(60.0);

    let total = vec2(beside + width, PAGE_TOP + height);
    // 下の区切り線も、この幅にする。
    ui.set_max_width(total.x);
    let (rect, _) = ui.allocate_exact_size(total, egui::Sense::hover());
    let (left, right) = rect.split_left_right_at_x(rect.left() + side);
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().vline(
        left.right() + TAB_GAP + stroke.width / 2.0,
        rect.y_range(),
        stroke,
    );
    let page = right.min + vec2(TAB_GAP + PAGE_LEFT, PAGE_TOP);
    let right = egui::Rect::from_min_size(page, vec2(width, height));

    let mut clicked = None;
    // 中身がはみ出しても画面の大きさに影響しないよう、場所を決めてから描く。
    let bleed = f32::from(SCROLL_BLEED);
    let place = |rect: egui::Rect| egui::UiBuilder::new().max_rect(rect.expand(bleed));
    let mut ui_left = ui.new_child(place(left).id_salt("tabs"));
    let shown = {
        // 線が切れないよう空けた分を、内側に戻す。
        let margin = egui::Margin::same(SCROLL_BLEED);
        let frame = egui::Frame::NONE.inner_margin(margin);
        frame.show(&mut ui_left, |ui| top(state, ui)).inner
    };
    egui::ScrollArea::vertical()
        .content_margin(SCROLL_BLEED)
        .auto_shrink(false)
        .show(&mut ui_left, |ui| {
            for (tab, label) in tabs {
                // 空の shortcut_text で、文字を左に寄せる。
                let button = egui::Button::selectable(Some(*tab) == shown, label)
                    .shortcut_text("")
                    .min_size(vec2(side, TAB_HEIGHT));
                let response = ui.add(button);
                if Some(*tab) == shown {
                    theme::mark_selected(ui.painter(), response.rect);
                }
                if response.clicked() {
                    clicked = Some(*tab);
                }
            }
        });
    let shown = clicked.or(shown);
    // スクロールの位置は、タブごとに覚える。
    let place_in_list = tabs.iter().position(|(tab, _)| Some(*tab) == shown);
    let id = ("page", place_in_list);
    let mut ui_right = ui.new_child(place(right).id_salt(id));
    egui::ScrollArea::both()
        .content_margin(SCROLL_BLEED)
        .auto_shrink(false)
        .show(&mut ui_right, |ui| {
            ui.set_max_width(width);
            add(state, ui, shown, height);
        });
    clicked
}

/// 検索で選んだ項目の行に、薄れていく地を敷き、見える所までスクロールする。中身を並べる前に呼ぶ。
/// 終わっていれば false。
fn spotlight(ui: &egui::Ui, light: &mut Spotlight) -> bool {
    let origin = ui.cursor().min.to_vec2();
    let rect = light.rect.translate(origin);
    let now = ui.input(|i| i.time);
    let since = *light.since.get_or_insert_with(|| {
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
        now
    });
    let left = SPOTLIGHT_SECONDS - (now - since);
    if left <= 0.0 {
        return false;
    }
    let row = Rect::from_x_y_ranges(ui.max_rect().x_range(), rect.y_range());
    let color = ui.visuals().selection.bg_fill;
    let color = color.gamma_multiply(SPOTLIGHT_ALPHA * (left / SPOTLIGHT_FADE).min(1.0) as f32);
    ui.painter().rect_filled(
        row.expand2(vec2(0.0, 3.0)),
        ui.visuals().widgets.hovered.corner_radius,
        color,
    );
    if left > SPOTLIGHT_FADE {
        let wait = std::time::Duration::from_secs_f64(left - SPOTLIGHT_FADE);
        ui.ctx().request_repaint_after(wait);
    } else {
        ui.ctx().request_repaint();
    }
    true
}

/// 右の中身の行の間を、表より広くする。設定の項目を並べる画面の最初に呼ぶ。
pub fn page_spacing(ui: &mut egui::Ui) {
    let spacing = ui.spacing_mut();
    spacing.item_spacing.y = PAGE_SPACING;
    spacing.interact_size.y = PAGE_ROW_HEIGHT;
}

/// 見出しと、その下に1段下げて並べる項目。
pub fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    let heading = ui.strong(title).rect;
    let body = ui.scope(|ui| indented(ui, add)).response.rect;
    settings_search::mark_section(ui, title, heading, body);
}

/// 見出しに属するものを、1段下げて置く。
pub fn indented(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let margin = egui::Margin {
        left: SECTION_INDENT,
        ..egui::Margin::ZERO
    };
    egui::Frame::NONE.inner_margin(margin).show(ui, add);
}

/// 次に同じ `ui` に出す [`tabbed`] の一覧を、`names` が入る幅より狭くしない。
/// 名前が変わる一覧で、名前を消しても画面の幅やボタンの位置が変わらないようにする。
pub fn keep_tab_width(ui: &egui::Ui, names: Vec<String>) {
    ui.data_mut(|d| d.insert_temp(kept_names_id(ui), names));
}

fn kept_names_id(ui: &egui::Ui) -> egui::Id {
    ui.scope_id().with("kept-tab-names")
}

/// 画面の下の「OK」「キャンセル」「適用」。「適用」は、`changed`（変更がある）ときだけ押せる。
pub fn buttons(ui: &mut egui::Ui, i18n: &I18n, changed: bool) -> Outcome {
    buttons_with_left(ui, i18n, changed, |_| ()).1
}

/// [`buttons`] の行の左端に、ダイアログの全体に効くボタンも置く。
pub fn buttons_with_left<L>(
    ui: &mut egui::Ui,
    i18n: &I18n,
    changed: bool,
    left: impl FnOnce(&mut egui::Ui) -> L,
) -> (L, Outcome) {
    let button = |ui: &mut egui::Ui, enabled: bool, key: &str| {
        dialog::button(ui, enabled, &i18n.tr(key), "").clicked()
    };
    dialog::footer_with_left(ui, left, |ui| {
        let ok = button(ui, true, "button-ok");
        let cancel = button(ui, true, "button-cancel");
        let apply = button(ui, changed, "button-apply");
        Outcome {
            apply: ok || apply,
            close: ok || cancel,
        }
    })
}

/// 数値の欄を、`widest`（入りうるいちばん長い値）が入る幅で出す。値やフォントが変わっても、
/// 欄やウィンドウの幅が変わらない。
pub fn steady(ui: &mut egui::Ui, widest: &str, widget: impl egui::Widget) -> egui::Response {
    let font = ui.style().drag_value_text_style.resolve(ui.style());
    let text = ui.fonts_mut(|f| {
        // 数字の幅が違うフォントでは、いちばん広い数字で数える。
        let digit = ('0'..='9')
            .map(|c| f.glyph_width(&font, c))
            .fold(0.0, f32::max);
        let width = |c: char| match c {
            '0'..='9' => digit,
            '-' => f.glyph_width(&font, '-').max(f.glyph_width(&font, '−')),
            c => f.glyph_width(&font, c),
        };
        widest.chars().map(width).sum::<f32>()
    });
    let default = ui.spacing().interact_size.x;
    let width = (text + ui.spacing().button_padding.x * 2.0).ceil() + 1.0;
    ui.spacing_mut().interact_size.x = default.max(width);
    let response = ui.add(widget);
    ui.spacing_mut().interact_size.x = default;
    response
}

/// 見出しをそろえた1行。
pub fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    row_with(ui, LABEL_WIDTH, label, add);
}

/// `Ui::indent` で下げた所の1行。中身の左の端は、下げていない行とそろえる。
pub fn sub_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    let width = LABEL_WIDTH - ui.spacing().indent;
    row_with(ui, width, label, add);
}

/// [`section`] の中の1行。中身の左の端は、下げていない行とそろえる。
pub fn section_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    row_with(ui, LABEL_WIDTH - f32::from(SECTION_INDENT), label, add);
}

fn row_with(ui: &mut egui::Ui, width: f32, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    let name = |ui: &mut egui::Ui| {
        ui.label(label);
    };
    row_named(ui, width, name, add);
}

/// 名前の代わりにチェックを置いた1行。中身の左の端は、`row` とそろう。
pub fn check_row(
    ui: &mut egui::Ui,
    checked: &mut bool,
    label: &str,
    add: impl FnOnce(&mut egui::Ui, bool),
) {
    let on = std::cell::Cell::new(*checked);
    let name = |ui: &mut egui::Ui| {
        ui.checkbox(checked, label);
        on.set(*checked);
    };
    row_named(ui, LABEL_WIDTH, name, |ui| add(ui, on.get()));
}

fn row_named(
    ui: &mut egui::Ui,
    width: f32,
    name: impl FnOnce(&mut egui::Ui),
    add: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        let height = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(
            vec2(width, height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(width);
                name(ui);
            },
        );
        add(ui);
    });
}

/// 0（使わない）のときは、範囲の最小を薄く見せる（DragValue が範囲に合わせて 0 を書き換えないよう、
/// 写しを見せる）。
fn limited_percent(
    ui: &mut egui::Ui,
    enabled: bool,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
) {
    let widest = format!("{} %", range.end());
    if enabled {
        steady(ui, &widest, percent(value, range));
    } else {
        let mut shown = (*value).max(*range.start());
        ui.add_enabled_ui(false, |ui| steady(ui, &widest, percent(&mut shown, range)));
    }
}

fn percent(value: &mut u32, range: std::ops::RangeInclusive<u32>) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
        .range(range)
        .speed(0.25)
        .suffix(" %")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_examples_follow_the_mode() {
        let mut s = Settings::default();
        assert_eq!(
            zoom_examples(&s),
            (
                "100% → 75% → 67% → 50%".into(),
                "100% → 125% → 150% → 200%".into()
            )
        );
        s.zoom_step_mode = ZoomStepMode::Fixed;
        s.zoom_step_below = 10;
        s.zoom_step_above = 50;
        assert_eq!(
            zoom_examples(&s),
            (
                "100% → 90% → 80% → 70%".into(),
                "100% → 150% → 200% → 250%".into()
            )
        );
    }

    #[test]
    fn apply_copies_only_dialog_items() {
        let ctx = egui::Context::default();
        let mut dialog = SettingsDialog::new(&Settings::default(), &ctx);
        dialog.draft.checker_size = 16.0;
        dialog.draft.window_width = 1.0;
        dialog.font_file = "  ".into();
        let mut target = Settings {
            window_width: 900.0,
            ..Settings::default()
        };
        assert!(!dialog.apply_to(&mut target));
        assert_eq!(target.checker_size, 16.0);
        assert_eq!(target.window_width, 900.0);
        assert_eq!(target.font_file, None);
        dialog.font_file = "/fonts/a.ttf".into();
        assert!(dialog.apply_to(&mut target));
        assert_eq!(target.font_file, Some(PathBuf::from("/fonts/a.ttf")));
    }

    #[test]
    fn keeps_changes_made_outside_while_open() {
        let ctx = egui::Context::default();
        let mut current = Settings::default();
        let mut dialog = SettingsDialog::new(&current, &ctx);
        // 画面で背景の大きさを直している間に、メニューで「中央に置く」を切り替えた。
        dialog.draft.checker_size = 16.0;
        current.center_window = !current.center_window;
        dialog.sync(&current);
        assert_eq!(dialog.draft.center_window, current.center_window);
        let mut target = current.clone();
        dialog.apply_to(&mut target);
        assert_eq!(target.checker_size, 16.0);
        assert_eq!(target.center_window, current.center_window);
        // 画面で直した項目は、外で変わっても直した値のまま。
        dialog.draft.zoom_step_below = 5;
        current.zoom_step_below = 20;
        dialog.sync(&current);
        assert_eq!(dialog.draft.zoom_step_below, 5);
    }

    fn each_page(mut check: impl FnMut(&Scanner, &str, &dyn Fn() -> SettingsDialog, Tab)) {
        let scanner = Scanner::new(&egui::Context::default());
        for tab in Tab::ALL {
            for (heights, _) in Heights::ALL {
                // 合わせ方で中身が変わるのは、漫画モードだけ。
                if tab != Tab::Manga && heights != Settings::default().manga.heights {
                    continue;
                }
                let make = || {
                    let mut draft = Settings::default();
                    draft.manga.heights = heights;
                    draft.zoom_step_mode = ZoomStepMode::Fixed;
                    draft.start_custom = true;
                    SettingsDialog::copy_for_search(draft)
                };
                check(&scanner, tab.key(), &make, tab);
            }
        }
    }

    /// 画面のどのチェックと丸も、変えたら「適用」で設定に移る。
    #[test]
    fn every_switch_is_applied() {
        let i18n = I18n::new(crate::i18n::Language::Ja);
        let current = Settings::default();
        let mut clicked = 0;
        each_page(|scanner, page, make, tab| {
            let switches = scanner.switches(CONTENT_SIZE.x, |ui| {
                make().page(ui, &i18n, tab, &current);
            });
            for (name, rect) in switches {
                let mut dialog = make();
                let mut target = dialog.draft.clone();
                scanner.click(CONTENT_SIZE.x, rect, |ui| {
                    dialog.page(ui, &i18n, tab, &current);
                });
                clicked += usize::from(dialog.draft != target);
                dialog.apply_to(&mut target);
                assert!(dialog.draft == target, "{page}: {name}");
            }
        });
        assert!(clicked > 40, "{clicked}");
    }

    /// 選択肢の一覧は、開かないと選択肢が描かれないので、検索に伝えておく。
    #[test]
    fn every_choice_can_be_searched() {
        let i18n = I18n::new(crate::i18n::Language::Ja);
        let current = Settings::default();
        each_page(|scanner, page, make, tab| {
            let silent = scanner.silent_boxes(CONTENT_SIZE.x, |ui| {
                make().page(ui, &i18n, tab, &current);
            });
            assert_eq!(silent, 0, "{page}");
        });
    }

    /// 設定の画面のために用意した言葉は、どれも検索で見つかる。
    #[test]
    fn every_setting_can_be_found() {
        // 項目ではないもの、例として値を入れて出すもの、別の画面で使うもの。
        const NOT_ITEMS: [&str; 32] = [
            "settings-title",
            "settings-search",
            "settings-search-none",
            "settings-export-title",
            "settings-import-title",
            "settings-exported",
            "settings-imported",
            "settings-import-applied",
            "settings-imported-bookmarks",
            "settings-export-bookmarks",
            "settings-export-bookmarks-note",
            "settings-export-choose",
            "settings-import-bookmarks",
            "settings-import-bookmarks-note",
            "settings-restored",
            "settings-export-error",
            "settings-import-error",
            "settings-import-not-settings",
            "settings-transfer-missing",
            "settings-transfer-missing-item",
            "settings-transfer-app",
            "settings-transfer-folder",
            "settings-zoom-step-example-in",
            "settings-zoom-step-example-out",
            "input-title",
            "input-key-add",
            "input-key-press",
            "input-key-first",
            "input-key-remove",
            "input-key-taken",
            "input-reset-one",
            "input-none",
        ];
        // Windows にだけ出す項目。
        const WINDOWS: [&str; 4] = [
            "settings-explorer-order",
            "settings-explorer-order-note",
            "settings-list-system",
            "settings-list-protected",
        ];
        let sources = [
            (crate::i18n::Language::Ja, include_str!("../locales/ja.ftl")),
            (crate::i18n::Language::En, include_str!("../locales/en.ftl")),
        ];
        for (language, source) in sources {
            let i18n = I18n::new(language);
            let ctx = egui::Context::default();
            let current = Settings::default();
            let entries =
                SettingsDialog::copy_for_search(current.clone()).entries(&ctx, &i18n, &current);
            for line in source.lines() {
                let Some((key, _)) = line.split_once(" = ") else {
                    continue;
                };
                let ours = key.starts_with("settings-") || key.starts_with("input-");
                let elsewhere = !cfg!(windows) && WINDOWS.contains(&key);
                if !ours || NOT_ITEMS.contains(&key) || elsewhere {
                    continue;
                }
                // 「{ $button }クリック」のようなものは、値を入れた形で出ている。
                let text = i18n.tr_args(key, &[("button", &i18n.tr("input-button-left"))]);
                let words = settings_search::words(&text);
                let hits = settings_search::search(&entries, &words);
                let found = words.is_empty() || !hits.is_empty();
                assert!(found, "{language:?} {key}: {text}");
            }
        }
    }

    #[test]
    fn choosing_a_result_opens_its_page() {
        let i18n = I18n::new(crate::i18n::Language::Ja);
        let ctx = egui::Context::default();
        let current = Settings::default();
        let mut dialog = SettingsDialog::copy_for_search(current.clone());
        let entries = dialog.entries(&ctx, &i18n, &current);
        // 今の合わせ方では出ていない項目も見つかる。
        let words = settings_search::words("漫画 縮小方法");
        let hits = settings_search::search(&entries, &words);
        let hit = hits.first().expect("found");
        assert!(matches!(hit.target, Target::Page(Tab::Manga, Some(_))));
        dialog.search.query = "縮小方法".into();
        dialog.search.open = true;
        dialog.go(hit.target);
        assert!(dialog.tab == Tab::Manga && !dialog.search.open);
        assert!(dialog.cancel_search() && !dialog.cancel_search());
        // キーは、別の画面で開く。
        let words = settings_search::words("Ctrl+S");
        let hits = settings_search::search(&entries, &words);
        dialog.go(hits.first().expect("found").target);
        assert!(matches!(
            dialog.take_input_target(),
            Some(InputTarget::Key(_))
        ));
        assert!(dialog.take_input_target().is_none());
    }

    /// 設定の画面の、色の一覧。
    fn colors(s: &Settings) -> Vec<(&'static str, Vec<u8>)> {
        let fill = s.manga.fill_color.map_or(Vec::new(), |c| c.to_vec());
        vec![
            ("checker_color1", s.checker_color1.to_vec()),
            ("checker_color2", s.checker_color2.to_vec()),
            ("filename_color", s.filename_color.to_vec()),
            ("filename_bg_color", s.filename_bg_color.to_vec()),
            ("cut_color", s.edit.cut_color.to_vec()),
            ("fill_color", fill),
        ]
    }

    /// 画面全体を描いて、押したり動かしたりする。
    struct Drive {
        ctx: egui::Context,
        i18n: I18n,
        dialog: SettingsDialog,
        current: Settings,
        /// 始める前の色。
        first: Vec<(&'static str, Vec<u8>)>,
        time: f64,
        nodes: Vec<(egui::Role, String, Rect)>,
    }

    impl Drive {
        fn new() -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut current = Settings::default();
            current.manga.fill_color = Some([10, 20, 30]);
            let mut drive = Self {
                ctx,
                i18n: I18n::new(crate::i18n::Language::Ja),
                dialog: SettingsDialog::copy_for_search(current.clone()),
                first: colors(&current),
                current,
                time: 0.0,
                nodes: Vec::new(),
            };
            drive.rest();
            drive
        }

        fn step(&mut self, events: Vec<egui::Event>) {
            self.time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 800.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut output = self.ctx.run_ui(input, |ui| {
                let outcome = self.dialog.show(ui.ctx(), &self.i18n, &self.current);
                if outcome.apply {
                    self.dialog.apply_to(&mut self.current);
                }
            });
            output.textures_delta.clear();
            let update = output.platform_output.accesskit_update.unwrap();
            let node = |(_, n): (_, egui::accesskit::Node)| {
                let b = n.bounds()?;
                let min = egui::pos2(b.x0 as f32, b.y0 as f32);
                let rect = Rect::from_min_max(min, egui::pos2(b.x1 as f32, b.y1 as f32));
                let text = n
                    .label()
                    .or(n.value())
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                Some((n.role(), text, rect))
            };
            self.nodes = update.nodes.into_iter().filter_map(node).collect();
        }

        fn rest(&mut self) {
            for _ in 0..2 {
                self.step(Vec::new());
            }
        }

        fn button(&mut self, pos: egui::Pos2, pressed: bool) {
            let modifiers = Modifiers::NONE;
            let button = egui::PointerButton::Primary;
            self.step(vec![egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            }]);
        }

        fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
            self.step(vec![egui::Event::PointerMoved(from)]);
            self.button(from, true);
            for i in 1..=4 {
                let pos = from + (to - from) * (i as f32 / 4.0);
                self.step(vec![egui::Event::PointerMoved(pos)]);
            }
            self.button(to, false);
            self.rest();
        }

        fn click(&mut self, pos: egui::Pos2) {
            self.drag(pos, pos);
        }

        /// 色のボタン。上から順。
        fn wells(&self) -> Vec<Rect> {
            let wells = self.nodes.iter().filter(|n| n.0 == egui::Role::ColorWell);
            let mut wells: Vec<Rect> = wells.map(|n| n.2).collect();
            wells.sort_by(|a, b| a.top().total_cmp(&b.top()));
            wells
        }

        /// 色を選ぶ小窓の、赤の欄。小窓が出ていなければ None。
        fn red(&self) -> Option<Rect> {
            let found = self
                .nodes
                .iter()
                .find(|n| n.0 == egui::Role::SpinButton && n.1.contains('R'));
            found.map(|n| n.2)
        }

        /// 小窓の、色の面と帯。背の高い順（面が先）。
        fn sliders(&self) -> Vec<Rect> {
            let wide = self
                .nodes
                .iter()
                .filter(|n| n.0 == egui::Role::Unknown && n.2.width() == 275.0);
            let mut wide: Vec<Rect> = wide.map(|n| n.2).collect();
            // 部品の届く順は決まっていない。
            wide.sort_by(|a, b| b.height().total_cmp(&a.height()));
            wide
        }

        /// 始める前から変わった色。
        fn changed(&self, now: &Settings) -> Vec<&'static str> {
            let pairs = colors(now).into_iter().zip(&self.first);
            pairs.filter(|(a, b)| a != *b).map(|(a, _)| a.0).collect()
        }

        /// 名前のある部品の真ん中。いくつかあれば、いちばん左のもの。
        fn named(&self, key: &str) -> egui::Pos2 {
            let name = self.i18n.tr(key);
            let found = self.nodes.iter().filter(|n| n.1 == name);
            let left = found.min_by(|a, b| a.2.left().total_cmp(&b.2.left()));
            left.expect(key).2.center()
        }
    }

    /// 切り取った所の色を変えて「透明にする」に戻し、適用してから、背景のページを見る。
    #[test]
    fn cut_color_does_not_reach_the_background() {
        let mut d = Drive::new();
        d.dialog.tab = Tab::Edit;
        d.rest();
        d.click(d.named("settings-cut-fill"));
        d.click(d.wells()[0].center());
        let area = d.sliders()[0];
        d.drag(area.center(), area.center() + vec2(60.0, 40.0));
        d.click(d.named("settings-cut-transparent"));
        assert!(d.red().is_none());
        d.click(d.named("settings-cut-transparent"));
        d.click(d.named("button-apply"));
        d.click(d.named("settings-tab-background"));
        d.click(d.named("button-apply"));
        assert!(d.current.edit.cut_transparent);
        assert_eq!(d.changed(&d.current), ["cut_color"]);
        assert_eq!(d.changed(&d.dialog.draft), ["cut_color"]);
    }

    /// 1つの色を変えても、小窓を出したままほかのページへ移っても、ほかの色は変わらない。
    /// 読み込んだ設定は、画面にだけ入る。反映する前なら、直しかけの値にも戻せる。
    #[test]
    fn an_import_waits_for_apply() {
        let ctx = egui::Context::default();
        let current = Settings::default();
        let mut dialog = SettingsDialog::copy_for_search(current.clone());
        dialog.draft.skip_count = 7;
        let new = |skip_count| Settings {
            skip_count,
            language: crate::settings::LanguageSetting::En,
            ..Settings::default()
        };
        dialog.import(new(33), Vec::new(), &ctx);
        dialog.import(new(44), Vec::new(), &ctx);
        dialog.sync(&current);
        assert_eq!(dialog.draft.skip_count, 44);
        dialog.discard_import();
        assert!(dialog.imported().is_none());
        assert_eq!(dialog.draft.skip_count, 7);

        // 読み込んだあとで直した値は、読み込んだ設定に重ねる。
        dialog.import(new(33), Vec::new(), &ctx);
        dialog.draft.end_sound = !current.end_sound;
        let mut target = dialog.imported().unwrap().0.clone();
        dialog.apply_to(&mut target);
        dialog.finish_import();
        assert_eq!(target.skip_count, 33);
        assert_eq!(target.language, new(0).language);
        assert_eq!(target.end_sound, !current.end_sound);
        dialog.sync(&target);
        assert_eq!(dialog.draft.skip_count, 33);
    }

    /// どのページも、見ただけでは変更にならない。
    #[test]
    fn apply_needs_a_change() {
        let mut d = Drive::new();
        for tab in Tab::ALL {
            d.dialog.go(Target::Page(tab, None));
            d.rest();
            assert!(!d.dialog.is_changed(), "{tab:?}");
        }
        let before = d.current.skip_count;
        d.dialog.draft.skip_count += 1;
        assert!(d.dialog.is_changed());
        d.dialog.draft.skip_count = before;
        assert!(!d.dialog.is_changed());
        d.dialog.draft.skip_count += 1;
        d.rest();
        d.click(d.named("button-apply"));
        assert_eq!(d.current.skip_count, before + 1);
        assert!(!d.dialog.is_changed());
        // メニューなどで変わっても、この画面の変更にはしない。
        d.current.center_window = !d.current.center_window;
        d.rest();
        assert!(!d.dialog.is_changed());
        d.dialog.font_file = "  ".into();
        assert!(!d.dialog.is_changed());
        d.dialog.font_file = "/a.ttf".into();
        assert!(d.dialog.is_changed());
        d.dialog.font_file.clear();
        let ctx = egui::Context::default();
        d.dialog.import(d.current.clone(), Vec::new(), &ctx);
        assert!(d.dialog.is_changed());
        d.dialog.discard_import();
        assert!(!d.dialog.is_changed());
    }

    #[test]
    fn colors_change_one_at_a_time() {
        let pages = [Tab::Background, Tab::FileName, Tab::Edit, Tab::Manga];
        let mut tried = 0;
        for from in pages {
            for to in pages.into_iter().filter(|to| *to != from) {
                // ページを替えるのは、一覧を押すか、検索（小窓の外を押さない）。
                for by_click in [true, false] {
                    let mut at = 0;
                    loop {
                        let mut d = Drive::new();
                        d.dialog.tab = from;
                        d.rest();
                        let Some(well) = d.wells().get(at).copied() else {
                            break;
                        };
                        at += 1;
                        d.click(well.center());
                        let red = d.red().expect("picker");
                        d.drag(red.center(), red.center() + vec2(60.0, 0.0));
                        // 色の面と、色相などの帯。
                        for p in d.sliders() {
                            d.drag(p.left_center() + vec2(40.0, 0.0), p.center());
                        }
                        let one = d.changed(&d.dialog.draft);
                        assert_eq!(one.len(), 1, "{from:?} {at}: {one:?}");
                        if d.red().is_none() {
                            d.click(d.wells()[at - 1].center());
                        }
                        let before = colors(&d.dialog.draft);
                        if by_click {
                            let pos = d.named(to.key());
                            d.click(pos);
                        } else {
                            d.dialog.go(Target::Page(to, None));
                            d.rest();
                        }
                        assert!(d.red().is_none(), "{from:?} -> {to:?} {by_click} {at}");
                        for x in [red.center(), red.center() + vec2(40.0, 90.0)] {
                            d.step(vec![egui::Event::PointerMoved(x)]);
                        }
                        d.rest();
                        assert_eq!(before, colors(&d.dialog.draft), "{from:?} -> {to:?}");
                        d.click(d.named("button-apply"));
                        assert_eq!(d.changed(&d.current), one, "{from:?} -> {to:?}");
                        tried += 1;
                    }
                }
            }
        }
        assert_eq!(tried, 36);
    }
}
