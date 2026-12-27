//! 設定の読み書き。ポータブル運用のみ：実行ファイルと同じフォルダに保存する。

use serde::{Deserialize, Serialize};

use crate::adjust_dialogs::AdjustSettings;
use crate::keymap::KeySettings;
use crate::manga::MangaSettings;
use crate::mouse::MouseSettings;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::app_info;
use crate::apps::App;
use crate::edit::EditSettings;
use crate::edit_dialogs::NewImage;
use crate::file_list::{ListRules, SortKey};
use crate::print::PrintSettings;
use crate::resample::Method;
use crate::save::SaveSettings;
use crate::select::SelectSettings;
use crate::size_dialogs::SizeSettings;
use crate::slide::SlideSettings;
use crate::theme::ThemeSetting;
use crate::view::{DisplayMode, FitOption, RotateOption};

/// サムネイルの大きさ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThumbSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl ThumbSize {
    pub const ALL: [(ThumbSize, &'static str); 3] = [
        (ThumbSize::Small, "thumbs-small"),
        (ThumbSize::Medium, "thumbs-medium"),
        (ThumbSize::Large, "thumbs-large"),
    ];

    /// 見本の一辺の上限（論理ピクセル）。
    pub fn points(self) -> f32 {
        match self {
            ThumbSize::Small => 80.0,
            ThumbSize::Medium => 128.0,
            ThumbSize::Large => 200.0,
        }
    }
}

/// サムネイルの設定（シート No.201）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ThumbSettings {
    /// 画面の下に並べて出す。
    pub strip: bool,
    pub size: ThumbSize,
}

/// ドラッグで拡大になる向き。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoomDrag {
    #[default]
    Right,
    Left,
    Up,
    Down,
}

impl ZoomDrag {
    pub const ALL: [(ZoomDrag, &'static str); 4] = [
        (ZoomDrag::Right, "input-zoom-right"),
        (ZoomDrag::Left, "input-zoom-left"),
        (ZoomDrag::Up, "input-zoom-up"),
        (ZoomDrag::Down, "input-zoom-down"),
    ];

    /// 動いた量のうち、拡大になる向きの分。
    pub fn amount(self, delta: egui::Vec2) -> f32 {
        match self {
            ZoomDrag::Right => delta.x,
            ZoomDrag::Left => -delta.x,
            ZoomDrag::Up => -delta.y,
            ZoomDrag::Down => delta.y,
        }
    }
}

/// キーとマウスの設定（シート No.174〜No.176）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputSettings {
    /// ホイールでスクロールする量（論理ピクセル）。
    pub wheel_scroll: f32,
    /// ホイールの感度（%）。大きいほど、少し回しただけで反応する。
    pub wheel_sensitivity: u32,
    /// ドラッグでスクロールする量と、ズームする速さ（%）。
    pub drag_scroll: u32,
    pub drag_zoom: u32,
    pub drag_zoom_direction: ZoomDrag,
    /// ドラッグでズームしている間は、画質より速さを優先する。
    pub drag_zoom_fast: bool,
    /// ドラッグとみなすまでに動かす量（論理ピクセル）。
    pub drag_slack: f32,
    /// ウィンドウを手前に出すためのクリックでは、クリックの機能を使わない。
    pub ignore_activating_click: bool,
    /// ホバースクロールで位置を判定する領域の、上下左右の余白（%）。
    pub hover_margin: u32,
    /// ホバースクロールの、カーソルの動きに対するスクロール量の最小（倍）。
    pub hover_min: f32,
    /// タッチ画面のジェスチャーを使う。
    pub gestures: bool,
    /// 既定から変えた割り当て。
    pub keys: KeySettings,
    pub mouse: MouseSettings,
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            wheel_scroll: 100.0,
            wheel_sensitivity: 100,
            drag_scroll: 100,
            drag_zoom: 100,
            drag_zoom_direction: ZoomDrag::Right,
            drag_zoom_fast: false,
            drag_slack: 4.0,
            ignore_activating_click: false,
            hover_margin: 10,
            hover_min: 0.0,
            gestures: true,
            keys: KeySettings::new(),
            mouse: MouseSettings::new(),
        }
    }
}

/// 登録できる移動先・コピー先の数（MassiGra と同じ）。
pub const REGISTERED_FOLDERS: usize = 10;

/// 移動先（コピー先）のフォルダー。相対パスは、表示中のファイルのフォルダーから。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TransferSettings {
    /// 前に使ったフォルダー。
    pub folder: String,
    /// 登録したフォルダー。
    pub registered: Vec<String>,
    /// ダイアログで、登録したフォルダーの一覧を出す。
    pub use_registered: bool,
    /// 行き先に同じ名前のファイルがあるときに、どうするか。
    #[serde(alias = "confirm", deserialize_with = "same_name")]
    pub same_name: SameName,
}

/// 移動・コピーの行き先に、同じ名前のファイルがあるとき。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SameName {
    /// どうするかを尋ねる。
    #[default]
    Ask,
    /// 番号を付けた名前にして、両方を残す。
    Rename,
    Overwrite,
}

impl SameName {
    pub const ALL: [Self; 3] = [Self::Ask, Self::Rename, Self::Overwrite];

    pub fn key(self) -> &'static str {
        match self {
            Self::Ask => "same-name-ask",
            Self::Rename => "same-name-rename",
            Self::Overwrite => "same-name-overwrite",
        }
    }
}

/// 前は「上書きするか確認する」（`confirm`）のオンとオフだったので、それも読む。
fn same_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<SameName, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        Confirm(bool),
        SameName(SameName),
    }
    Ok(match Saved::deserialize(d)? {
        Saved::Confirm(true) => SameName::Ask,
        Saved::Confirm(false) => SameName::Overwrite,
        Saved::SameName(s) => s,
    })
}

impl Default for TransferSettings {
    fn default() -> Self {
        Self {
            folder: String::new(),
            registered: Vec::new(),
            use_registered: false,
            same_name: SameName::Ask,
        }
    }
}

impl TransferSettings {
    /// `i` 番目（0 から）に登録したフォルダー。登録していなければ空。
    pub fn registered(&self, i: usize) -> &str {
        self.registered.get(i).map_or("", |s| s.trim())
    }
}

/// ファイル操作の設定（シート No.158〜No.161）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileSettings {
    /// 名前を変えたら、新しい名前の場所に並べ直す。
    pub sort_after_rename: bool,
    /// ごみ箱に入れる前に確かめる。
    pub confirm_delete: bool,
    /// ごみ箱に入れずに消す前に確かめる。
    pub confirm_delete_forever: bool,
    /// 削除したファイルをごみ箱に入れる（外すと、直接消す）。
    pub use_trash: bool,
    /// 削除や移動をしたら、次のファイルを表示する（外すと、そのまま表示を続ける）。
    pub next_after_removal: bool,
    pub move_to: TransferSettings,
    pub copy_to: TransferSettings,
}

impl Default for FileSettings {
    fn default() -> Self {
        Self {
            sort_after_rename: true,
            confirm_delete: true,
            confirm_delete_forever: true,
            use_trash: true,
            next_after_removal: true,
            move_to: TransferSettings::default(),
            copy_to: TransferSettings::default(),
        }
    }
}

/// ステータスバーに表示する項目（シート No.184）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusBarSettings {
    pub name: bool,
    pub size: bool,
    pub depth: bool,
    pub frame: bool,
    pub order: bool,
    pub sort: bool,
    pub zoom: bool,
    pub format: bool,
    pub file_size: bool,
    pub memory: bool,
    pub modified: bool,
    pub load_time: bool,
}

impl StatusBarSettings {
    /// 選ぶ画面に並べる順（バーの左から）の、オン・オフと名前（翻訳のキー）。
    pub fn items(&mut self) -> [(&mut bool, &'static str); 12] {
        [
            (&mut self.name, "settings-status-name"),
            (&mut self.size, "settings-status-size"),
            (&mut self.depth, "settings-status-depth"),
            (&mut self.frame, "settings-status-frame"),
            (&mut self.order, "settings-status-order"),
            (&mut self.sort, "settings-status-sort"),
            (&mut self.zoom, "settings-status-zoom"),
            (&mut self.format, "settings-status-format"),
            (&mut self.file_size, "settings-status-file-size"),
            (&mut self.memory, "settings-status-memory"),
            (&mut self.modified, "settings-status-modified"),
            (&mut self.load_time, "settings-status-load-time"),
        ]
    }
}

impl Default for StatusBarSettings {
    fn default() -> Self {
        Self {
            name: true,
            size: true,
            depth: true,
            frame: true,
            order: true,
            sort: true,
            zoom: true,
            format: true,
            file_size: true,
            memory: true,
            modified: true,
            load_time: true,
        }
    }
}

/// 表示言語の選び方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LanguageSetting {
    /// OSの言語設定に従う。
    #[default]
    Auto,
    Ja,
    En,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: LanguageSetting,
    /// 配色。
    pub theme: ThemeSetting,
    /// 画面の文字に使うフォントファイル。空ならOSのフォントから選ぶ。
    pub font_file: Option<PathBuf>,
    /// 画面の文字に使う OS のフォントの名前（ファイルが無いとき）。空なら決まった順で選ぶ。
    pub font_family: Option<String>,
    pub display_mode: DisplayMode,
    /// どの辺を基準に合わせるか。
    pub fit_option: FitOption,
    /// 表示するときに画像を回す。
    pub rotate: RotateOption,
    /// ズーム固定：画像を替えても倍率を保つ。
    pub zoom_lock: bool,
    /// 画像をウィンドウの中央に表示する（外すと左上。全画面では常に中央）。
    pub center_image: bool,
    /// ウィンドウ（デスクトップ）に合わせるときの拡大の上限（%）。0 なら上限なし。
    pub fit_max_enlarge_percent: u32,
    /// 拡大して表示するときに補間するか（オフならドット絵向けの単純拡大）。
    pub interpolate_on_zoom_in: bool,
    /// 縮小したときに補間するか（オフなら Simple）。ズームのときに使う。
    pub interpolate_on_zoom_out: bool,
    /// ウィンドウ表示のときの縮小方法と拡大方法。
    pub window_shrink: Method,
    pub window_enlarge: Method,
    /// 全画面表示のときの縮小方法と拡大方法。
    pub fullscreen_shrink: Method,
    pub fullscreen_enlarge: Method,
    /// この倍率（%）以上の拡大は単純拡大（Simple）にする。0 なら使わない。
    pub simple_enlarge_from_percent: u32,
    /// 画面の表示でリニア光で計算する（重くなる）。
    pub linear_light_display: bool,
    /// アニメーション画像をアニメーション表示する（オフなら最初のフレームだけ）。
    pub animate: bool,
    /// アニメーションの読むのが間に合わないとき、フレームを飛ばして再生の時間を優先する
    /// （オフなら、そのフレームを待って全フレームを表示する）。
    pub anim_keep_time: bool,
    /// ほかの画像から戻ってきたとき、アニメーションを続きから再生する（オフなら先頭から）。
    pub anim_resume: bool,
    /// ウィンドウの中の大きさ（論理ピクセル）。
    pub window_width: f32,
    pub window_height: f32,
    /// 閉じたときのウィンドウの外枠の左上（論理ピクセル）。まだ無ければ None（中央に置く）。
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
    /// 閉じたときのウィンドウの外枠の大きさ（論理ピクセル）と拡大率。画面外の補正に使う。
    pub window_outer_width: f32,
    pub window_outer_height: f32,
    pub window_scale: f32,
    /// 閉じたときに最大化・全画面だったか。
    pub window_maximized: bool,
    pub window_fullscreen: bool,
    /// 起動するとき、ウィンドウを画面の中央に置く（外すと前回の位置）。
    pub center_window: bool,
    /// 起動するとき、前回が最大化なら最大化、全画面なら全画面で開く。
    pub restore_window_state: bool,
    /// 常に手前に表示する。
    pub always_on_top: bool,
    /// キャプション（タイトルバー）と枠を表示する。外すと枠なしのウィンドウ。
    pub show_caption: bool,
    /// キャプションにフルパスを出す（外すとファイル名だけ）。
    pub caption_full_path: bool,
    /// 画像の上にファイル名を出す：全画面のとき / キャプションを隠したとき。
    pub filename_in_fullscreen: bool,
    pub filename_without_caption: bool,
    /// 全画面のとき、しばらく動かさないマウスカーソルを隠す。
    pub hide_cursor_in_fullscreen: bool,
    pub show_menu_bar: bool,
    pub show_toolbar: bool,
    /// 画像が表示領域より大きい向きに、スクロールバーを出す。
    pub show_scroll_bars: bool,
    pub show_status_bar: bool,
    /// ステータスバーに表示する項目。
    pub status_bar: StatusBarSettings,
    /// ツールバーのボタンを中央にそろえる / 大きくする。
    pub toolbar_center: bool,
    pub toolbar_large: bool,
    /// カーソルを上・下の端に寄せたときだけ、ツールバーとステータスバーを出す（画像に重ねる）。
    /// 全画面のときは、この設定によらずいつもそうする。Ctrl か Shift を押している間は出さない。
    pub auto_bars: bool,
    /// ウィンドウの大きさを画像に合わせるとき、ツールバーより狭くしない。
    pub toolbar_min_width: bool,
    /// メニューバー・ツールバー・ステータスバーの高さ（論理ピクセル）。描いたときに覚え、
    /// 次の起動で、画面の準備ができる前の仮の表示の位置を決めるのに使う。
    pub menu_bar_height: f32,
    pub toolbar_height: f32,
    pub status_bar_height: f32,
    /// 透明な部分の背景：市松模様にするか（外すと色1の一色）、模様の1マスの大きさ、2つの色。
    pub checker_tile: bool,
    pub checker_size: f32,
    pub checker_color1: [u8; 3],
    pub checker_color2: [u8; 3],
    /// ズームイン・アウトの刻み。
    pub zoom_step_mode: ZoomStepMode,
    /// 一定の刻みのとき、100% 未満と 100% 以上の1回あたりの増減（% ポイント）。
    pub zoom_step_below: u32,
    pub zoom_step_above: u32,
    /// 画像の上に出すファイル名の、位置・文字の大きさ・色・背景。
    pub filename_corner: Corner,
    pub filename_size: f32,
    pub filename_color: [u8; 3],
    pub filename_background: bool,
    pub filename_bg_color: [u8; 4],
    /// 起動時の位置と大きさを指定する（前回の位置や中央の代わりに）。位置は外枠の左上、
    /// 大きさはウィンドウの内側（論理ピクセル）。
    pub start_custom: bool,
    pub start_x: f32,
    pub start_y: f32,
    pub start_width: f32,
    pub start_height: f32,
    /// ファイルの並び順。
    pub sort: SortKey,
    pub sort_reverse: bool,
    /// 名前の数字の並びを数として比べる。
    pub sort_natural: bool,
    /// 一覧に、隠しファイル / システムファイル / 保護されたオペレーティング システム ファイルも入れる。
    pub list_hidden: bool,
    pub list_system: bool,
    pub list_protected: bool,
    /// フォルダーを見張り、変わったら一覧に反映する。
    pub watch_folder: bool,
    /// 表示中のファイルが無くなったとき、次のファイルに移る（外すと、そのまま表示を続ける）。
    pub leave_when_gone: bool,
    /// スキップで移る数。
    pub skip_count: u32,
    /// 一覧の最後・最初に着いたとき。
    pub end_action: EndAction,
    pub end_sound: bool,
    /// 前のフォルダー / 前隣のフォルダー / 親フォルダーに移ったとき、先頭のファイルを出す（外すと末尾）。
    pub prev_folder_first: bool,
    pub prev_sibling_first: bool,
    pub parent_first: bool,
    /// 「ジャンプ」のダイアログで、見本を出す。
    pub jump_preview: bool,
    /// 前・次のフォルダーなどで移るときも、それまで見ていたファイルを履歴に入れる。
    pub history_folder_moves: bool,
    /// 最近開いたファイルを、次の起動でも使えるよう保存する。
    pub save_history: bool,
    /// 起動時に、前回終わったときのファイルを開く。
    pub open_last_file: bool,
    /// キーとマウス。
    pub input: InputSettings,
    pub manga: MangaSettings,
    pub slide: SlideSettings,
    pub print: PrintSettings,
    pub files: FileSettings,
    pub save: SaveSettings,
    pub edit: EditSettings,
    pub select: SelectSettings,
    pub size: SizeSettings,
    pub adjust: AdjustSettings,
    /// 画像の情報で、使われている色の数を数える。
    pub count_colors: bool,
    pub new_image: NewImage,
    pub thumbnails: ThumbSettings,
    /// 「他のアプリで開く」のアプリ。空なら初期状態。
    pub apps: Vec<App>,
    /// ホバースクロール：ボタンを押さずにカーソルを動かすと、その位置に合わせてスクロールする。
    pub hover_scroll: bool,
    /// エクスプローラーから開いたとき、その並び順にする（Windows だけ）。
    pub explorer_order: bool,
    /// 多重起動を許可する。外すと（既定）、動いているウィンドウで開く。
    pub allow_multiple: bool,
    /// 動いているウィンドウで開いたとき / ファイルをドロップしたとき、ウィンドウを手前に出す。
    pub activate_on_handover: bool,
    pub activate_on_drop: bool,
    /// 前回終わったときのファイル（`open_last_file` のときだけ保存する）。
    pub last_file: Option<PathBuf>,
    /// 最近開いたファイル（`save_history` のときだけ保存する）。
    pub history: Vec<PathBuf>,
}

/// 一覧の最後（最初）で、さらに次（前）へ進もうとしたときの動き。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EndAction {
    /// どうするかをダイアログで尋ねる。
    Dialog,
    /// 何もしない。
    Stay,
    /// 反対の端へ移る。
    Loop,
    /// 次（前）のフォルダーへ移る。
    NextFolder,
}

impl EndAction {
    pub const ALL: [(EndAction, &'static str); 4] = [
        (EndAction::Dialog, "settings-end-dialog"),
        (EndAction::Stay, "settings-end-stay"),
        (EndAction::Loop, "settings-end-loop"),
        (EndAction::NextFolder, "settings-end-next-folder"),
    ];
}

/// ズームの刻み方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ZoomStepMode {
    /// 決まった倍率の表（… 50% 75% 100% 125% 150% 200% …）を順にたどる。
    Table,
    /// 一定の % ずつ増やす・減らす（100% 未満と以上で別の刻み）。
    Fixed,
}

/// 画像の上に文字を出す場所。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Settings {
    /// 画面の文字に使うフォントの指定。
    pub fn user_font(&self) -> crate::fonts::UserFont {
        crate::fonts::UserFont {
            file: self.font_file.clone(),
            family: self.font_family.clone(),
        }
    }

    /// 一覧に入れるファイルと並べ方。`seed` はランダムに並べるときの種。
    pub fn list_rules(&self, seed: u64) -> ListRules {
        ListRules {
            sort: self.sort,
            reverse: self.sort_reverse,
            natural: self.sort_natural,
            hidden: self.list_hidden,
            system: self.list_system,
            protected: self.list_protected,
            seed,
            view_order: None,
            renamed: Arc::default(),
        }
    }

    /// 全画面で始めるか。
    pub fn starts_fullscreen(&self) -> bool {
        self.restore_window_state && self.window_fullscreen
    }

    /// 画面の下に並べるサムネイルの高さ（余白とスクロールバーを含む）。
    pub fn strip_height(&self) -> f32 {
        self.thumbnails.size.points() + 20.0
    }

    /// ウィンドウ表示のとき、画像の上に場所を取るバーの高さ（上・下）。
    /// 自動で出し入れするバーは画像に重ねるので数えない。
    pub fn bar_heights(&self) -> (f32, f32) {
        let mut top = 0.0;
        if self.show_menu_bar {
            top += self.menu_bar_height;
        }
        if self.show_toolbar && !self.auto_bars {
            top += self.toolbar_height;
        }
        let mut bottom = if self.show_status_bar && !self.auto_bars {
            self.status_bar_height
        } else {
            0.0
        };
        if self.thumbnails.strip {
            bottom += self.strip_height();
        }
        (top, bottom)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LanguageSetting::Auto,
            theme: ThemeSetting::default(),
            font_file: None,
            font_family: None,
            display_mode: DisplayMode::FitLargeOnly,
            fit_option: FitOption::Inside,
            rotate: RotateOption::None,
            zoom_lock: false,
            center_image: true,
            fit_max_enlarge_percent: 0,
            interpolate_on_zoom_in: true,
            animate: true,
            interpolate_on_zoom_out: true,
            window_shrink: Method::Lanczos3,
            window_enlarge: Method::Lanczos3,
            fullscreen_shrink: Method::Lanczos3,
            fullscreen_enlarge: Method::Lanczos3,
            simple_enlarge_from_percent: 400,
            linear_light_display: false,
            anim_keep_time: false,
            anim_resume: false,
            window_width: 1024.0,
            window_height: 768.0,
            window_x: None,
            window_y: None,
            window_outer_width: 0.0,
            window_outer_height: 0.0,
            window_scale: 1.0,
            window_maximized: false,
            window_fullscreen: false,
            center_window: false,
            restore_window_state: true,
            always_on_top: false,
            show_caption: true,
            caption_full_path: false,
            filename_in_fullscreen: true,
            filename_without_caption: true,
            hide_cursor_in_fullscreen: true,
            show_menu_bar: true,
            show_toolbar: true,
            show_scroll_bars: true,
            show_status_bar: true,
            status_bar: StatusBarSettings::default(),
            toolbar_center: false,
            toolbar_large: false,
            auto_bars: false,
            toolbar_min_width: true,
            menu_bar_height: 25.0,
            toolbar_height: 32.0,
            status_bar_height: 25.0,
            checker_tile: true,
            checker_size: 8.0,
            checker_color1: [0x66, 0x66, 0x66],
            checker_color2: [0x99, 0x99, 0x99],
            zoom_step_mode: ZoomStepMode::Table,
            zoom_step_below: 10,
            zoom_step_above: 25,
            filename_corner: Corner::TopLeft,
            filename_size: 14.0,
            filename_color: [230, 230, 230],
            filename_background: true,
            filename_bg_color: [0, 0, 0, 160],
            start_custom: false,
            start_x: 100.0,
            start_y: 100.0,
            start_width: 1024.0,
            start_height: 768.0,
            sort: SortKey::Name,
            sort_reverse: false,
            sort_natural: true,
            list_hidden: false,
            list_system: false,
            list_protected: false,
            watch_folder: true,
            leave_when_gone: true,
            skip_count: 10,
            end_action: EndAction::Dialog,
            end_sound: false,
            prev_folder_first: false,
            prev_sibling_first: false,
            parent_first: false,
            jump_preview: true,
            history_folder_moves: false,
            save_history: true,
            input: InputSettings::default(),
            manga: MangaSettings::default(),
            slide: SlideSettings::default(),
            print: PrintSettings::default(),
            files: FileSettings::default(),
            save: SaveSettings::default(),
            edit: EditSettings::default(),
            select: SelectSettings::default(),
            size: SizeSettings::default(),
            adjust: AdjustSettings::default(),
            count_colors: false,
            new_image: NewImage::default(),
            thumbnails: ThumbSettings::default(),
            apps: Vec::new(),
            hover_scroll: false,
            open_last_file: false,
            explorer_order: true,
            allow_multiple: false,
            activate_on_handover: true,
            activate_on_drop: true,
            last_file: None,
            history: Vec::new(),
        }
    }
}

/// 設定ファイルの場所。`dir_of` は、実行ファイルのフォルダーから、設定を置くフォルダーを決める。
pub fn settings_path(dir_of: impl FnOnce(&Path) -> PathBuf) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(dir_of(exe.parent()?).join(app_info::settings_file_name()))
}

/// 読み込む設定ファイル。新しい名前のファイルが無く、前の名前のファイルがあればそちらを読む。
pub fn load_path(path: &Path) -> PathBuf {
    // 調べられなかったとき（ほかのプロセスが置き換えている最中など）は、あるものとして扱う。
    if path.try_exists().unwrap_or(true) {
        return path.to_path_buf();
    }
    let Some(dir) = path.parent() else {
        return path.to_path_buf();
    };
    app_info::OLD_SETTINGS_FILE_NAMES
        .iter()
        .map(|name| dir.join(name))
        .find(|p| p.exists())
        .unwrap_or_else(|| path.to_path_buf())
}

/// フォルダに書き込めるかを、実際に小さなファイルを作って確かめる。
pub fn is_dir_writable(dir: &Path) -> bool {
    // 続けて起動したときにほかのプロセスとぶつからないよう、プロセスごとに名前を変える。
    let pid = std::process::id();
    let probe = dir.join(format!(".{}-write-test-{pid}", app_info::APP_ID));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// ほかのプロセスがファイルを使っている間は失敗することがあるので（Windows）、少し待って試し直す。
fn retry<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    const TRIES: u32 = 10;
    for _ in 1..TRIES {
        match f() {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            result => return result,
        }
    }
    f()
}

pub fn read_file(path: &Path) -> std::io::Result<String> {
    retry(|| std::fs::read_to_string(path))
}

/// 書きかけで壊れないよう、一時ファイルに書いてから置き換える。
pub fn replace_file(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
    let result =
        retry(|| std::fs::write(&tmp, text)).and_then(|()| retry(|| std::fs::rename(&tmp, path)));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// 設定を保存する係。動いている間は裏のスレッドで保存し、終わるときは済むまで待つ。
pub struct Saver {
    path: PathBuf,
    /// 最後に頼んだ保存の番号。
    requested: u64,
    /// 最後に書いた保存の番号。後から頼んだものを、先に頼んだもので上書きしない。
    written: Arc<Mutex<u64>>,
}

impl Saver {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            requested: 0,
            written: Arc::default(),
        }
    }

    fn write(path: &Path, number: u64, written: &Mutex<u64>, s: &Settings) -> std::io::Result<()> {
        let mut written = written.lock().unwrap_or_else(PoisonError::into_inner);
        if *written > number {
            return Ok(());
        }
        *written = number;
        s.save_to(path)
    }

    /// 裏で保存する。失敗しても、終わるときにもう一度保存するので知らせない。
    pub fn save_in_background(&mut self, settings: Settings) {
        self.requested += 1;
        let (path, number, written) = (self.path.clone(), self.requested, self.written.clone());
        std::thread::spawn(move || Self::write(&path, number, &written, &settings));
    }

    /// 頼んだ保存が、すべて済んでいる。
    pub fn is_idle(&self) -> bool {
        self.written.try_lock().is_ok_and(|w| *w == self.requested)
    }

    /// 保存し終わるまで待つ。
    pub fn save_now(&mut self, settings: &Settings) -> std::io::Result<()> {
        self.requested += 1;
        Self::write(&self.path, self.requested, &self.written, settings)
    }
}

impl Settings {
    /// 読み込む。ファイルが無い・壊れている場合は既定値を返す（壊れていたらその旨も返す）。
    pub fn load_from(path: &Path) -> (Self, Option<String>) {
        match read_file(path) {
            Ok(text) => match toml::from_str::<Settings>(&text) {
                Ok(mut s) => {
                    s.manga.drop_old_fill_color();
                    (s, None)
                }
                Err(e) => (Settings::default(), Some(e.to_string())),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Settings::default(), None),
            Err(e) => (Settings::default(), Some(e.to_string())),
        }
    }

    /// 保存してある「多重起動を許可する」の値だけを読む。
    pub fn saved_allow_multiple(path: &Path) -> Option<bool> {
        let text = std::fs::read_to_string(path).ok()?;
        let table: toml::Table = toml::from_str(&text).ok()?;
        table.get("allow_multiple")?.as_bool()
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
            return Ok(()); // 変わっていない。
        }
        replace_file(path, &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.toml");
        let s = Settings {
            language: LanguageSetting::En,
            theme: ThemeSetting::SabiNeko,
            font_file: Some(PathBuf::from("/fonts/a.ttf")),
            display_mode: DisplayMode::Original,
            window_width: 800.0,
            ..Default::default()
        };
        s.save_to(&path).unwrap();
        let (loaded, err) = Settings::load_from(&path);
        assert!(err.is_none());
        assert_eq!(loaded, s);
        assert_eq!(Settings::saved_allow_multiple(&path), Some(false));
        let missing = dir.path().join("none.toml");
        assert_eq!(Settings::saved_allow_multiple(&missing), None);
    }

    #[test]
    fn saver_keeps_the_latest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.toml");
        let mut saver = Saver::new(path.clone());
        let with_width = |w: u32| Settings {
            window_width: w as f32,
            ..Default::default()
        };
        for w in 0..20 {
            saver.save_in_background(with_width(w));
        }
        saver.save_now(&with_width(100)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(Settings::load_from(&path).0, with_width(100));
        // 一時ファイルを残さない。
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    /// 閉じるのと起動するのが重なっても、必ずどれかの保存の結果が読める。
    #[test]
    fn loading_while_saving_never_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.toml");
        let saved = |w: u32| Settings {
            window_width: 2000.0 + w as f32,
            ..Default::default()
        };
        saved(0).save_to(&path).unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| (0..200).for_each(|w| saved(w).save_to(&path).unwrap()));
            scope.spawn(|| {
                for _ in 0..200 {
                    let (s, err) = Settings::load_from(&load_path(&path));
                    assert!(err.is_none() && s.window_width >= 2000.0);
                }
            });
        });
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let (s, err) = Settings::load_from(&dir.path().join("none.toml"));
        assert!(err.is_none());
        assert_eq!(s, Settings::default());
    }

    /// 1つだった削除の確認の設定は、ごみ箱に入れるときの確認として引き継ぐ。
    #[test]
    fn old_delete_confirmation_is_only_for_the_trash() {
        let s: Settings = toml::from_str("[files]\nconfirm_delete = false\n").unwrap();
        assert!(!s.files.confirm_delete);
        assert!(s.files.confirm_delete_forever);
    }

    #[test]
    fn old_overwrite_confirmation_is_carried_over() {
        let text = "[files.move_to]\nconfirm = false\n[files.copy_to]\nconfirm = true\n";
        let mut s: Settings = toml::from_str(text).unwrap();
        assert_eq!(s.files.move_to.same_name, SameName::Overwrite);
        assert_eq!(s.files.copy_to.same_name, SameName::Ask);
        s.files.copy_to.same_name = SameName::Rename;
        let again: Settings = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
        assert_eq!(again, s);
    }

    #[test]
    fn partial_file_fills_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.toml");
        std::fs::write(&path, "language = \"ja\"\n").unwrap();
        let (s, err) = Settings::load_from(&path);
        assert!(err.is_none());
        assert_eq!(s.language, LanguageSetting::Ja);
        assert_eq!(s.display_mode, Settings::default().display_mode);
    }

    #[test]
    fn broken_file_reports_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.toml");
        std::fs::write(&path, "language = [").unwrap();
        let (s, err) = Settings::load_from(&path);
        assert!(err.is_some());
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn writable_check() {
        let dir = tempfile::tempdir().unwrap();
        assert!(is_dir_writable(dir.path()));
        assert!(!is_dir_writable(&dir.path().join("no-such-dir")));
    }

    #[test]
    fn reads_old_settings_file_when_new_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let new = dir.path().join(app_info::settings_file_name());
        assert_eq!(load_path(&new), new);
        let old = dir.path().join(app_info::OLD_SETTINGS_FILE_NAMES[0]);
        std::fs::write(&old, "").unwrap();
        assert_eq!(load_path(&new), old);
        std::fs::write(&new, "").unwrap();
        assert_eq!(load_path(&new), new);
    }
}
