//! 画面と操作。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{
    Color32, ColorImage, Key, Modifiers, Rect, Sense, TextureHandle, TextureOptions, Vec2,
    ViewportCommand, pos2, vec2,
};

use crate::adjust::Preset;
use crate::adjust_dialogs::Compare;
use crate::anim_history::{HISTORY_BYTES, History, ShownFrame};
use crate::anim_stream::Due;
use crate::app_info;
use crate::archive;
use crate::assoc;
use crate::bookmarks::{self, Bookmarks, BookmarksDialog};
use crate::command::{
    Action, Menu, MethodSlot, NameKind, NewWindow, ScrollAmount, ScrollDir, Transfer,
};
use crate::dialog;
use crate::drop_zone;
use crate::edit::Quick;
use crate::file_list::{FileList, IMAGE_EXTENSIONS, ListRules, SortKey, Updated, is_image_path};
use crate::first_paint::FirstPaint;
use crate::folder_nav::{self, FolderMove};
use crate::folder_watch::{self, FolderWatch, Scan};
use crate::fonts;
use crate::help::{self, ListDialog, ListOutcome, Topic};
use crate::history;
use crate::i18n::{I18n, Language};
use crate::input_dialog::{InputDialog, InputTab};
use crate::jump::{self, JumpDialog};
use crate::keymap::{Keymap, Shortcut};
use crate::loader::{
    self, LoadOptions, LoadedImage, Loader, Preload, PrescaleFn, Request, StartAt,
};
use crate::manga::{Join, Pages};
use crate::mouse::{self, Drag, Mouse, MouseMap};
use crate::os_input::{self, Clipboard, OsInput};
use crate::os_open;
use crate::raise;
use crate::resample::{Method, Params, Region};
use crate::scaler::{self, Job, ScaleKey, Scaled, Scaler, Source};
use crate::scrollbar;
use crate::select::Unit;
use crate::settings::{
    self, Corner, EndAction, LanguageSetting, Saver, Settings, ThumbSize, ZoomStepMode,
};
use crate::settings_dialog::{SettingsDialog, indented, steady};
use crate::single_instance::{self, Handover, Inbox};
use crate::slide::{self, Slide, SlideSettings};
use crate::sound;
use crate::source;
use crate::steady;
use crate::theme::{self, ThemeSetting};
use crate::toolbar::{self, Icon, Item};
use crate::touch::{Room, Swipe, Touch};
use crate::view::{self, DisplayMode, Fit, FitOption, RotateOption, ViewState};
use crate::view_order::ViewOrder;

mod adjust;
mod compare;
mod edit;
pub mod files;
mod info;
mod output;
mod select;
pub use output::ShownImage;
mod thumbs;
mod transfer;

/// 画像に重ねる知らせの文字の色。地は、どの配色でも黒。
const TOAST_COLOR: Color32 = Color32::from_rgb(0xf0, 0xc0, 0x50);
/// 一時的な知らせを出しておく秒数。
const TOAST_SECONDS: f64 = 4.0;
/// 書庫を開くとき、画面を止めて待つ時間。これより長くかかるなら、裏で続ける。
const OPEN_WAIT: Duration = Duration::from_millis(150);
/// 画像に合わせてウィンドウの大きさを変えるときの、いちばん小さい大きさ（論理ピクセル）。
const MIN_AUTO_WINDOW: Vec2 = vec2(320.0, 200.0);
/// 自動で出し入れするバーを出す、上・下の端からの距離（論理ピクセル）。
const AUTO_BAR_ZONE: f32 = 24.0;
/// ウィンドウを画像に合わせるとき、大きい画像でもタスクバーに重ならないよう空けておく高さ（論理ピクセル）。
/// winit はOSの作業領域を教えてくれないので、決め打ちにする。
const TASKBAR_ALLOWANCE: f32 = 48.0;
/// 全画面でマウスカーソルを隠すまでの秒数。
const CURSOR_HIDE_SECONDS: f32 = 1.5;
/// 全画面の切り替えのあと、ウィンドウの位置を覚えずに待つ時間（秒）。
const FULLSCREEN_SETTLE_SECONDS: f64 = 1.0;
/// 全画面で始めるときの覆いを外す前に、全画面で描いておく回数。
const COVERED_FRAMES: u32 = 3;
/// ダイアログの題名の欄の余白（論理ピクセル）。egui は、同じ余白を中身にも付ける。
const DIALOG_MARGIN: egui::Vec2 = egui::vec2(10.0, 6.0);
/// 中身にだけ足す余白（論理ピクセル）。合わせて左右 20、上下 16 になる。
const DIALOG_BODY_MARGIN: egui::Vec2 = egui::vec2(10.0, 10.0);
/// 左に一覧のあるダイアログの、中身にだけ足す余白（論理ピクセル）。合わせて四方とも 10 で、
/// 一覧と縦の線の間と同じになる。
const DIALOG_TABBED_MARGIN: egui::Vec2 = egui::vec2(0.0, 4.0);
/// ダイアログの下のふちまでの余白（論理ピクセル）。ボタンの上の線との間も、これにそろえる。
pub const DIALOG_BOTTOM: f32 = DIALOG_MARGIN.y + DIALOG_BODY_MARGIN.y;
pub const DIALOG_TABBED_BOTTOM: f32 = DIALOG_MARGIN.y + DIALOG_TABBED_MARGIN.y;
/// 題名の欄と中身の余白の合計（論理ピクセル）。ウィンドウに収まる大きさを決めるときに引く。
pub const DIALOG_MARGINS: egui::Vec2 = egui::vec2(
    (DIALOG_MARGIN.x + DIALOG_BODY_MARGIN.x) * 2.0,
    DIALOG_MARGIN.y * 4.0 + DIALOG_BODY_MARGIN.y * 2.0,
);
/// ダイアログの行どうしの間（論理ピクセル）。
const DIALOG_SPACING: f32 = 8.0;
/// 関連付けのダイアログの幅（論理ピクセル）。
const ASSOC_DIALOG_WIDTH: f32 = 400.0;
/// バージョン情報の幅の上限。長い知らせは、この幅で折り返す。
const ABOUT_DIALOG_WIDTH: f32 = 360.0;

/// ダイアログの枠：テーマの枠に、そろえた内側の余白を付ける。中身は [`dialog_body`] か
/// [`tabbed_body`] で包む。
pub fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::from(DIALOG_MARGIN))
}

/// ダイアログの中身を、題名の欄より広い余白で包む。
pub fn dialog_body<R>(add: impl FnOnce(&mut egui::Ui) -> R) -> impl FnOnce(&mut egui::Ui) -> R {
    padded(DIALOG_BODY_MARGIN, add)
}

/// 左に一覧のあるダイアログの中身を包む。一覧のまわりが間延びしないよう、左右の余白は足さない。
pub fn tabbed_body<R>(add: impl FnOnce(&mut egui::Ui) -> R) -> impl FnOnce(&mut egui::Ui) -> R {
    padded(DIALOG_TABBED_MARGIN, add)
}

fn padded<R>(
    margin: egui::Vec2,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> impl FnOnce(&mut egui::Ui) -> R {
    move |ui| {
        egui::Frame::NONE
            .inner_margin(egui::Margin::from(margin))
            .show(ui, add)
            .inner
    }
}
/// 設定やウィンドウの状態が変わってから、保存するまでの時間（秒）。
const SAVE_DELAY_SECONDS: f64 = 0.3;
/// ホイール1段ぶんとみなすスクロール量（論理ピクセル）。
const WHEEL_STEP: f32 = 40.0;
/// ドラッグでズームするとき、1論理ピクセルあたりの倍率の変化（自然対数）。
const DRAG_ZOOM_RATE: f32 = 0.005;
/// ウィンドウが手前に来てからこの時間（秒）のうちに押したら、手前に出すためのクリックとみなす。
const ACTIVATING_CLICK_SECONDS: f64 = 0.15;

/// 履歴のメニューに出すフォルダーの場所の、長さの上限（文字数）。
const HISTORY_LABEL_CHARS: usize = 40;
/// メニューに並べるしおりの数（残りは一覧の画面で選ぶ）。
const MENU_BOOKMARKS: usize = 10;
/// 一覧の端に着いた音を、続けて鳴らさない間隔（秒）。
const END_SOUND_INTERVAL_SECONDS: f64 = 0.5;

/// 割り当てに使わなかった切り取り・コピー・貼り付けのキーを、入力欄などが受け取る形に替える。
fn clipboard_events(ctx: &egui::Context, windows: bool) {
    let mut paste = false;
    ctx.input_mut(|i| {
        i.events.retain_mut(|e| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = *e
            else {
                return true;
            };
            match os_input::clipboard(key, modifiers, windows) {
                Some(Clipboard::Cut) => *e = egui::Event::Cut,
                Some(Clipboard::Copy) => *e = egui::Event::Copy,
                Some(Clipboard::Paste) => {
                    paste = true;
                    return false;
                }
                None => {}
            }
            true
        });
    });
    // クリップボードの中身は、eframe が読んで次の描画で渡してくる。
    if paste {
        ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
    }
}

/// 数値の欄に入力を向け、中身をすべて選ぶ（そのまま打てば置き換わる）。
pub fn focus_number(ctx: &egui::Context, response: &egui::Response) {
    use egui::text::{CCursor, CCursorRange};
    response.request_focus();
    let mut state = egui::TextEdit::load_state(ctx, response.id).unwrap_or_default();
    // 長めに選んでおけば、文字の終わりで止まる。
    let all = CCursorRange::two(CCursor::new(0), CCursor::new(64));
    state.cursor.set_char_range(Some(all));
    state.store(ctx, response.id);
}

/// アニメーションの、見ていたところ。
#[derive(Clone, Copy)]
struct AnimPlace {
    frame: usize,
    /// 一時停止していた。
    paused: bool,
}

/// 関連付けのダイアログの中身。
struct AssocDialog {
    /// OS に登録してある様子。チェックは、いつもこれを表す。
    status: assoc::Status,
    /// 最後の操作の結果。
    message: Option<Result<String, String>>,
}

impl AssocDialog {
    fn new() -> Self {
        Self {
            status: assoc::status(),
            message: None,
        }
    }
}

/// 拡大縮小エンジンで出力を丸ごと作る大きさの上限（画素数）。超えたら見えている範囲だけを作る。
/// できた画像の転送は画面のスレッドで行われるので、大きすぎると操作が止まる。
const FULL_SCALE_MAX_PIXELS: u64 = 12_000_000;
/// 見えている範囲だけを作るとき、まわりに余分に作る幅（画素）。スクロールしても作り直しを減らす。
const SCALE_MARGIN: u32 = 512;
/// 前と後ろに、それぞれ先読みする枚数の上限。
const PREFETCH_RANGE: usize = 3;
/// 先読みに使うメモリの目安（バイト）。大きい画像では、これに収まるよう先読みの枚数を減らす。
const PREFETCH_BYTES: u64 = 768 * 1024 * 1024;
/// ウィンドウの大きさや倍率が変わってから、先読みを読み直すまでの時間（秒）。
/// 枠をドラッグしている間に何度も読み直さないよう、落ち着くのを待つ。
const PREFETCH_SETTLE_SECONDS: f64 = 0.2;
/// アニメーションを続きから再生するとき、そのフレームが読めるまで表示を待つ長さ。
/// これより遅ければ、先に最初のフレームを見せる。
const ANIM_SEEK_WAIT: Duration = Duration::from_millis(500);
/// 続けて送ったとき、途中の画像とみなす範囲（枚数）。
const ON_THE_WAY_RANGE: usize = 50;

/// 拡大縮小の条件を決めるのに使う設定。先読みのスレッドにも渡す。
#[derive(Debug, Clone, Copy)]
pub struct ScaleRules {
    shrink: Method,
    enlarge: Method,
    interpolate_on_zoom_in: bool,
    interpolate_on_zoom_out: bool,
    simple_enlarge_from_percent: u32,
    linear_light: bool,
    max_side: u32,
    ppp: f32,
}

/// 拡大縮小の計画。
pub struct ScalePlan {
    pub params: Params,
    /// 見えている範囲（出力の画素で、左・上・右・下）。
    visible: [u32; 4],
}

impl ScaleRules {
    pub fn new(s: &Settings, fullscreen: bool, max_texture_side: u32, ppp: f32) -> Self {
        let (shrink, enlarge) = if fullscreen {
            (s.fullscreen_shrink, s.fullscreen_enlarge)
        } else {
            (s.window_shrink, s.window_enlarge)
        };
        Self {
            shrink,
            enlarge,
            interpolate_on_zoom_in: s.interpolate_on_zoom_in,
            interpolate_on_zoom_out: s.interpolate_on_zoom_out,
            simple_enlarge_from_percent: s.simple_enlarge_from_percent,
            linear_light: s.linear_light_display,
            max_side: max_texture_side.min(8192),
            ppp,
        }
    }

    /// 縮小か拡大か、と倍率から、使う方式を決める。
    fn method(&self, shrink: bool, percent: f32, manual: bool) -> Method {
        if shrink {
            if manual && !self.interpolate_on_zoom_out {
                Method::Simple
            } else {
                self.shrink
            }
        } else if (self.simple_enlarge_from_percent > 0
            && percent >= self.simple_enlarge_from_percent as f32 - 0.01)
            || (manual && !self.interpolate_on_zoom_in)
        {
            Method::Simple
        } else {
            self.enlarge
        }
    }

    /// 大きさ `image` の画像を `rect` に描くときの条件。見えていなければ None。
    pub fn plan(
        &self,
        image: (u32, u32),
        rect: Rect,
        area: Rect,
        manual: bool,
    ) -> Option<ScalePlan> {
        let ppp = self.ppp;
        let dw = (rect.width() * ppp).round() as u32;
        let dh = (rect.height() * ppp).round() as u32;
        let visible = rect.intersect(area);
        if dw == 0 || dh == 0 || !visible.is_positive() {
            return None;
        }
        let vx0 = (((visible.min.x - rect.min.x) * ppp).floor().max(0.0) as u32).min(dw);
        let vy0 = (((visible.min.y - rect.min.y) * ppp).floor().max(0.0) as u32).min(dh);
        let vx1 = (((visible.max.x - rect.min.x) * ppp).ceil() as u32).min(dw);
        let vy1 = (((visible.max.y - rect.min.y) * ppp).ceil() as u32).min(dh);
        let shrink = dw < image.0 || dh < image.1;
        // 画面に出す倍率（ステータスバーと同じ。高DPIの拡大率を除いた値）。
        let percent = rect.width() / image.0 as f32 * 100.0;
        let max_side = self.max_side;
        let region =
            if dw <= max_side && dh <= max_side && dw as u64 * dh as u64 <= FULL_SCALE_MAX_PIXELS {
                Region::full(dw, dh)
            } else {
                let x0 = vx0.saturating_sub(SCALE_MARGIN);
                let y0 = vy0.saturating_sub(SCALE_MARGIN);
                let x1 = (vx1 + SCALE_MARGIN).min(dw).min(x0 + max_side);
                let y1 = (vy1 + SCALE_MARGIN).min(dh).min(y0 + max_side);
                Region {
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                }
            };
        Some(ScalePlan {
            params: Params {
                dst_width: dw,
                dst_height: dh,
                region,
                method: self.method(shrink, percent, manual),
                linear_light: self.linear_light,
            },
            visible: [vx0, vy0, vx1, vy1],
        })
    }
}

/// どこから開かれたか。
pub struct Origin {
    /// 起動したときに渡されたファイルと、そのとき手前にあったウィンドウ。
    pub handover: Handover,
    /// 多重起動を許可しないときの、受け取り口。
    pub inbox: Option<Inbox>,
}

type FontSet = (egui::FontDefinitions, fonts::FontReport);

/// ウィンドウとGPUの準備を待つ間に、並行して進めておく仕事。
pub struct Startup {
    theme: theme::Follower,
    fonts: std::thread::JoinHandle<FontSet>,
    preload: Option<Preload>,
    /// GPU の準備ができる前の、仮の表示。
    first_paint: Option<FirstPaint>,
    /// 設定のフォルダーに書き込めないときの警告。ファイルを作って調べるので、
    /// ウイルス対策などで時間がかかっても起動を待たせないよう、裏で調べる。
    readonly_warning: std::thread::JoinHandle<Option<String>>,
}

impl Startup {
    /// `picture` は、最初の画像の画素の送り先（仮の表示をするとき）。
    pub fn begin(
        settings: &Settings,
        theme: theme::Follower,
        settings_dir: Option<&Path>,
        initial_path: Option<&Path>,
        first_paint: Option<FirstPaint>,
    ) -> Self {
        let dir = settings_dir.map(Path::to_path_buf);
        let user_font = settings.user_font();
        let picture = first_paint.as_ref().map(FirstPaint::picture_sender);
        Self {
            theme,
            fonts: std::thread::spawn(move || fonts::quick_font_definitions(&user_font)),
            // 漫画モードでは、つなげる相手が決まってから読む。
            preload: initial_path
                .filter(|_| !settings.manga.on)
                .and_then(|p| first_file(p, settings))
                .and_then(|p| Preload::start(p, settings.animate, settings.rotate, picture)),
            first_paint,
            readonly_warning: std::thread::spawn(move || {
                dir.filter(|d| !settings::is_dir_writable(d))
                    .map(|d| format!("readonly:{}", d.display()))
            }),
        }
    }
}

/// 起動時に最初に出す画像。フォルダーのときと、書庫の目次がすぐに読めないときは None。
fn first_file(path: &Path, settings: &Settings) -> Option<PathBuf> {
    if FileList::archive_of(path).is_none() {
        return path.is_file().then(|| path.to_path_buf());
    }
    if settings.sort == SortKey::Random {
        return None; // どれが最初になるかは、開くまで決まらない。
    }
    let list = Opening::start(path, settings.list_rules(0), || {});
    let list = list.wait(Duration::from_millis(100))?.ok()?;
    list.current().map(Path::to_path_buf)
}

/// 裏で開いている書庫。目次を読むのに時間がかかることがあるため（縮めた tar など）。
struct Opening {
    path: PathBuf,
    rx: Receiver<std::io::Result<FileList>>,
}

impl Opening {
    /// `notify_ui` は、終わったときに呼ぶ。
    fn start(path: &Path, rules: ListRules, notify_ui: impl FnOnce() + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let target = path.to_path_buf();
        std::thread::spawn(move || {
            let _ = tx.send(FileList::open(&target, &rules));
            notify_ui();
        });
        let path = path.to_path_buf();
        Self { path, rx }
    }

    /// `time` まで待つ。まだ終わらなければ None。
    fn wait(&self, time: Duration) -> Option<std::io::Result<FileList>> {
        match self.rx.recv_timeout(time) {
            Ok(result) => Some(result),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Err(std::io::ErrorKind::Other.into())),
        }
    }
}

pub struct SabiApp {
    settings: Settings,
    settings_path: Option<PathBuf>,
    saver: Option<Saver>,
    /// 最後に見た設定と、変わったのを保存する時刻（egui の時計で秒）。
    last_settings: Settings,
    save_at: Option<f64>,
    theme: theme::Follower,
    i18n: I18n,
    os_locale: Option<String>,

    loader: Loader,
    /// 表示するために読み込み中のファイル（先読みの結果がこれなら、そのまま表示に使う）。
    pending_path: Option<PathBuf>,
    /// そのとき頼んだ、見開きの相手。
    pending_partner: Option<PathBuf>,
    /// 漫画モードで、見開きにするかを決めるための、画像の大きさの覚え。
    pages: Pages,
    /// 動いている自動スライドと、始める前のダイアログ（開いていれば、直している設定）。
    slide: Option<Slide>,
    slide_dialog: Option<SlideSettings>,
    /// 起動時の指定で、画像が出たら自動スライドを始める。
    slide_on_open: bool,
    touch: Touch,
    /// カーソルの、前の位置（ホバースクロールのため）。
    hover_at: Option<egui::Pos2>,
    /// 今の画像を読んだときの、つなげ方（設定が変わったら読み直す）。
    join: Option<Join>,
    /// 先読みした画像（表示中の前後のファイル）。
    cache: HashMap<PathBuf, LoadedImage>,
    /// 最後に動いた向き（+1 で次へ、-1 で前へ）。先に読む側を決める。
    direction: isize,
    /// アニメーションの表示中のフレームと、次のフレームに進む時刻（egui の時計で秒）。
    anim_frame: usize,
    anim_next: f64,
    /// 自動で出し入れするツールバーとステータスバーを前のフレームで出した場所（カーソルが
    /// その上にある間は出したままにする）。
    auto_bar_rects: [Option<Rect>; 2],
    /// 一時停止中。
    anim_paused: bool,
    /// 一時停止中に「次のフレーム」を頼まれ、まだ読めていない。
    anim_step_pending: bool,
    /// 前のフレームへ戻るために最初から読み直していて、このフレームまで進める。
    anim_seek: Option<usize>,
    /// 覚えていたフレームを出したあとで、読むスレッドの時刻を合わせ直す。
    anim_resync: bool,
    /// 表示したフレームの覚え（前へ戻るため）。
    anim_history: History,
    /// 離れたアニメーションの、見ていたところ（続きから再生するため。閉じるまで覚える）。
    anim_places: HashMap<PathBuf, AnimPlace>,

    /// 拡大縮小エンジン。
    scaler: Scaler,
    scaled: Option<Scaled>,
    scale_requested: Option<ScaleKey>,
    /// 先読みした画像の縮小を、今の表示領域に合わせて作り直している最中のもの。
    rescale_requested: Option<ScaleKey>,
    /// 元の画素を手放した画像を表示したので、読み直しを頼んだファイル。
    source_requested: Option<PathBuf>,
    /// 表示領域や倍率の目印（決まった大きさの画像の縮小の条件）と、それが変わった時刻。
    prescale_mark: (Option<Params>, f64),

    list: FileList,
    /// フォルダーを見張る係。最初の画像を出してから作る（起動を遅らせないため）。
    folder_watch: Option<FolderWatch>,
    keymap: Keymap,
    mouse: Mouse,
    mouse_map: MouseMap,
    input_dialog: Option<InputDialog>,
    /// 右クリックなどで出しているメニューと、その位置。
    popup_menu: Option<(Menu, egui::Pos2)>,
    /// この回の描画を始めたときに、メニューが開いていたか。メニューを描くと、同じ回のうちに
    /// 閉じることがあるので、先に見ておく。
    menu_was_open: bool,
    /// ドラッグでズームしている間、高画質の縮小を作らない。
    fast_zoom: bool,
    /// ウィンドウが手前に来た時刻（秒）。
    focused_at: f64,
    inbox: Option<Inbox>,
    /// 起動した後で受け付け口を開くのを、待っている。
    inbox_rx: Option<Receiver<Inbox>>,
    /// 「多重起動を許可する」の、設定ファイルで最後に見た（保存した）値。
    saved_allow_multiple: bool,
    /// エクスプローラーから開いたファイルと、そのとき手前にあったウィンドウ。並び順を読み始めたら None。
    from_explorer: Option<(PathBuf, u64)>,
    /// 裏で読んでいる並び順（読めなければ None が届く）と、メニューで選んだかどうか。
    view_order_rx: Option<(Receiver<Option<ViewOrder>>, bool)>,
    /// 今のフォルダーの、エクスプローラーでの並び順。
    view_order: Option<Arc<ViewOrder>>,
    /// ランダムに並べるときの種。
    random_seed: u64,
    /// ウィンドウが手前にあったか（手前に来たときに、見張れない場所の一覧を読み直す）。
    was_focused: bool,
    /// 一覧の端に着いたときのダイアログ（開いていれば、+1 は最後、-1 は最初）。
    end_dialog: Option<isize>,
    jump_dialog: Option<JumpDialog>,
    bookmarks: Bookmarks,
    bookmarks_dialog: Option<BookmarksDialog>,
    /// 設定と一緒に、しおりも書き出すか、読み込むかを選ぶダイアログ。
    bookmarks_choice: Option<transfer::BookmarksChoice>,
    /// しおりを読む前か、ウィンドウが手前に無い（手前に来たら、読み直す）。
    bookmarks_stale: bool,
    /// 前・次のフォルダーなどを探している最中。
    folder_search: Option<folder_nav::Search>,
    /// 開いている最中の書庫。
    opening: Option<Opening>,
    files: files::Files,
    editing: edit::Editing,
    selecting: select::Selecting,
    adjusting: adjust::Adjusting,
    thumbs: thumbs::ThumbView,
    info: info::InfoPanel,
    output: output::Output,
    /// OS の画面の親にする、このウィンドウの番号（Windows だけ。ほかは 0）。
    owner: isize,
    /// 最近開いたファイル（新しい順）。
    history: Vec<PathBuf>,
    visit: history::Visit,
    /// 端に着いた音を、最後に鳴らした時刻（egui の時計で秒）。
    end_sound_at: f64,
    image: Option<LoadedImage>,
    view: ViewState,
    checker: TextureHandle,
    /// 市松模様のテクスチャを作ったときの2つの色（設定が変わったら作り直す）。
    checker_colors: ([u8; 3], [u8; 3]),

    /// 画面に出しておく知らせ（読み込みの失敗、設定の警告など）。
    error: Option<String>,
    warnings: Vec<String>,
    /// そのうち、選んだフォントが使えないことの警告。
    font_warning: Option<String>,

    /// 残りのフォントを裏で読んでいるスレッドからの受け取り口。読み終えたら None。
    all_fonts: Option<Receiver<FontSet>>,
    all_fonts_started: bool,
    fullscreen: bool,
    /// 全画面の切り替えを頼んでから、OS 側が落ち着くまでの時刻（egui の時計で秒）。
    /// その間はウィンドウの位置を覚えず、OS からの全画面の状態も読まない
    /// （切り替えの途中の位置や大きさを覚えてしまうと、次に開いたときにずれる）。
    fullscreen_settle_until: f64,
    /// 前回全画面で終わったので、最初のフレームで全画面にする。
    fullscreen_on_start: bool,
    /// 全画面で始めるときの覆い（first_paint.rs）を外すまでに、全画面で描いた回数。外したら None。
    covered_frames: Option<u32>,
    about_open: bool,
    list_dialog: Option<ListDialog>,
    help_error: Arc<Mutex<Option<String>>>,
    /// リンクや設定のフォルダーを開けなかったときの、文のキーと理由（バージョン情報に出す）。
    /// 別のスレッドから書く。
    about_error: Arc<Mutex<Option<(&'static str, String)>>>,
    settings_dialog: Option<SettingsDialog>,
    title: String,
    wheel_accum: f32,
    /// 画像を出しているところ。変更前と変更後を並べている間は、変更後の右半分。
    image_area: Rect,
    /// 画像を出せるところの全体。
    view_area: Rect,
    /// 2枚並べているとき、左の画像までの幅。
    pane: Option<f32>,
    /// 左の画像の上で操作しているとき、右の画像の同じ所として扱うためのずれ。
    pointer_shift: Vec2,
    /// 画像の上に一時的に出す知らせと、消す時刻（egui の時計で秒）。
    toast: Option<(String, f64)>,
    /// 今の知らせは、表示中の画像についてのもの（ほかの画像に替わったら消す）。
    toast_of_image: bool,
    /// 起動時に開くファイル（最初の描画で表示領域を決めてから開く）。
    initial_path: Option<PathBuf>,
    /// 画像に合わせてウィンドウの大きさを変える（次の描画の終わりに行う）。
    want_window_fit: bool,
    /// GPU の準備ができる前の仮の表示。最初の描画で受け取って終わらせる。
    first_paint: Option<FirstPaint>,
    /// ズームのダイアログ（開いていれば入力中の倍率 %）。
    zoom_dialog: Option<f32>,
    /// ズームのダイアログを開いたばかり（入力欄に入力を向ける）。
    zoom_dialog_opened: bool,
    /// 関連付けのダイアログ（開いていれば中身）。
    assoc_dialog: Option<AssocDialog>,
}

impl SabiApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        settings: Settings,
        settings_path: Option<PathBuf>,
        warnings: Vec<String>,
        initial_path: Option<PathBuf>,
        startup: Startup,
        origin: Origin,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        os_input::set_context(ctx);
        let keymap = Keymap::new(&settings.input.keys);
        let mouse_map = MouseMap::new(&settings.input.mouse);
        let allow_multiple = settings.allow_multiple;
        let mut theme = startup.theme;
        theme.begin(ctx);

        let (defs, report) = startup
            .fonts
            .join()
            .unwrap_or_else(|_| fonts::build_font_definitions(&settings.user_font()));
        ctx.set_fonts(defs);

        let os_locale = sys_locale::get_locale();
        let i18n = I18n::new(Language::resolve(settings.language, os_locale.as_deref()));

        let mut warnings = warnings;
        warnings.extend(startup.readonly_warning.join().ok().flatten());
        warnings.extend(report.user_font_error.clone());

        let checker = make_checker(ctx, settings.checker_color1, settings.checker_color2);
        let checker_colors = (settings.checker_color1, settings.checker_color2);

        // 全画面はウィンドウを作るときではなく、最初のフレームで頼む。作るときに頼むと
        // Windows では全画面にならないことがあり、戻したときの位置も正しく残らない。
        let settings_fullscreen_on_start = settings.starts_fullscreen();
        let mut app = Self {
            bookmarks: Bookmarks::new(
                settings_path
                    .as_ref()
                    .map(|p| p.with_file_name(app_info::bookmarks_file_name())),
            ),
            saver: settings_path.clone().map(Saver::new),
            last_settings: settings.clone(),
            save_at: None,
            join: settings
                .manga
                .join(settings.rotate, theme::palette().canvas),
            settings,
            settings_path,
            theme,
            i18n,
            os_locale,
            loader: Loader::new(ctx.clone(), startup.preload),
            pending_partner: None,
            pages: Pages::default(),
            slide: None,
            slide_dialog: None,
            slide_on_open: origin.handover.slide,
            touch: Touch::default(),
            hover_at: None,
            pending_path: None,
            cache: HashMap::new(),
            direction: 1,
            anim_frame: 0,
            anim_next: 0.0,
            auto_bar_rects: [None, None],
            anim_paused: false,
            anim_step_pending: false,
            anim_seek: None,
            anim_resync: false,
            anim_history: History::new(HISTORY_BYTES),
            anim_places: HashMap::new(),
            scaler: Scaler::new(ctx.clone()),
            scaled: None,
            scale_requested: None,
            rescale_requested: None,
            source_requested: None,
            prescale_mark: (None, 0.0),
            list: FileList::default(),
            folder_watch: None,
            keymap,
            mouse: Mouse::default(),
            mouse_map,
            input_dialog: None,
            popup_menu: None,
            menu_was_open: false,
            fast_zoom: false,
            focused_at: f64::NEG_INFINITY,
            inbox: origin.inbox,
            inbox_rx: None,
            saved_allow_multiple: allow_multiple,
            from_explorer: None,
            view_order_rx: None,
            view_order: None,
            random_seed: random_number(),
            was_focused: true,
            end_dialog: None,
            jump_dialog: None,
            bookmarks_dialog: None,
            bookmarks_choice: None,
            bookmarks_stale: true,
            folder_search: None,
            opening: None,
            files: files::Files::default(),
            editing: edit::Editing::default(),
            selecting: select::Selecting::default(),
            adjusting: adjust::Adjusting::default(),
            thumbs: thumbs::ThumbView::default(),
            info: info::InfoPanel::default(),
            output: output::Output::default(),
            owner: 0,
            history: Vec::new(),
            visit: history::Visit::default(),
            end_sound_at: f64::NEG_INFINITY,
            image: None,
            view: ViewState::default(),
            checker,
            checker_colors,
            error: None,
            warnings,
            font_warning: report.user_font_error,
            all_fonts: None,
            all_fonts_started: false,
            fullscreen: false,
            fullscreen_settle_until: 0.0,
            fullscreen_on_start: settings_fullscreen_on_start,
            covered_frames: (cfg!(windows) && settings_fullscreen_on_start).then_some(0),
            about_open: false,
            list_dialog: None,
            help_error: Arc::default(),
            about_error: Arc::default(),
            settings_dialog: None,
            title: String::new(),
            wheel_accum: 0.0,
            image_area: Rect::NOTHING,
            view_area: Rect::NOTHING,
            pane: None,
            pointer_shift: Vec2::ZERO,
            toast: None,
            toast_of_image: false,
            initial_path: None,
            want_window_fit: false,
            first_paint: startup.first_paint,
            zoom_dialog: None,
            zoom_dialog_opened: false,
            assoc_dialog: None,
        };
        app.history = app.settings.history.clone();
        // 設定の警告は翻訳が決まってから文章にする。
        app.translate_startup_warnings();
        // 最初の画像は、GPUのテクスチャの上限が分かる最初の描画のときに開く。
        app.initial_path = initial_path;
        let Handover {
            path, foreground, ..
        } = origin.handover;
        app.from_explorer = path.map(|p| (p, foreground));
        if let Some(inbox) = &app.inbox {
            inbox.wake(ctx.clone());
        }
        app
    }

    /// 残りのフォントを裏で読み、読み終えたら足す。最初の画像を出すのと取り合わないよう、
    /// 読み込みが落ち着いてから始める。
    fn load_all_fonts(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.all_fonts {
            match rx.try_recv() {
                Ok((defs, report)) => {
                    ctx.set_fonts(defs);
                    // 前に選んでいたフォントの警告は、もう要らない。
                    let old = std::mem::replace(&mut self.font_warning, report.user_font_error);
                    self.warnings.retain(|w| Some(w) != old.as_ref());
                    self.warnings.extend(self.font_warning.clone());
                    self.all_fonts = None;
                }
                Err(TryRecvError::Disconnected) => self.all_fonts = None,
                Err(TryRecvError::Empty) => {}
            }
        } else if !self.all_fonts_started && !self.is_waiting() && self.initial_path.is_none() {
            self.all_fonts_started = true;
            let (tx, rx) = channel();
            let user_font = self.settings.user_font();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(fonts::build_font_definitions(&user_font));
                ctx.request_repaint();
            });
            self.all_fonts = Some(rx);
        }
    }

    /// フォントの指定が変わったら、読み直して差し替える。
    fn reload_fonts(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let user_font = self.settings.user_font();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(fonts::build_font_definitions(&user_font));
            repaint.request_repaint();
        });
        self.all_fonts_started = true;
        self.all_fonts = Some(rx);
    }

    fn translate_startup_warnings(&mut self) {
        for w in &mut self.warnings {
            if let Some(dir) = w.strip_prefix("readonly:") {
                *w = self.i18n.tr_args("warn-settings-readonly", &[("dir", dir)]);
            } else if let Some(name) = w.strip_prefix("user-name:") {
                *w = self.i18n.tr_args("warn-user-name", &[("name", name)]);
            } else if let Some(reason) = w.strip_prefix("broken:") {
                *w = self
                    .i18n
                    .tr_args("warn-settings-broken", &[("reason", reason)]);
            }
        }
    }

    /// ほかのウィンドウが「多重起動しない」を変えて保存していたら、それに合わせる。
    /// 合わせないと、古い値を持ったウィンドウを閉じたときに、元の設定に書き戻してしまう。
    fn sync_allow_multiple(&mut self) {
        // 自分の保存が済む前のファイルは、古い。
        if self.saver.as_ref().is_some_and(|s| !s.is_idle()) {
            return;
        }
        let path = self.settings_path.as_deref();
        if let Some(saved) = path.and_then(Settings::saved_allow_multiple)
            && saved != self.saved_allow_multiple
        {
            self.saved_allow_multiple = saved;
            self.settings.allow_multiple = saved;
        }
    }

    /// 多重起動を許可しなくなったら、渡されたファイルを受け取る役になる。ほかのウィンドウが
    /// 受け取っていれば任せ、それが終わったら代わる。
    /// 一度開いた受け付け口は、許可する設定に戻しても閉じない（使われないだけで、害が無い）。
    fn follow_allow_multiple(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true)));
        if focused {
            self.sync_allow_multiple();
        }
        if let Some(inbox) = self.inbox_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.inbox = Some(inbox);
            self.inbox_rx = None;
        }
        if self.settings.allow_multiple || self.inbox.is_some() || self.inbox_rx.is_some() {
            return;
        }
        let dir = self.settings_path.as_deref().and_then(Path::parent);
        self.inbox_rx = dir.map(|d| single_instance::open_when_free(d, ctx.clone()));
    }

    /// 後から起動したものから渡されたファイルを開く。
    fn poll_inbox(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.inbox.is_none() {
            return;
        }
        // 最初の描画で表示領域が決まり、起動時のファイルを開くまで待つ。
        if self.image_area == Rect::NOTHING || self.initial_path.is_some() {
            ctx.request_repaint();
            return;
        }
        while let Some(h) = self.inbox.as_ref().and_then(Inbox::try_recv) {
            if self.settings.activate_on_handover {
                raise::to_front(ctx, frame);
            }
            if let Some(path) = h.path {
                self.open_path(ctx, &path);
                self.from_explorer = Some((path, h.foreground));
            }
            // 保存するかを尋ねるときは、手前に出さない設定でも、気付けるように出す。
            if self.editing.is_asking() && !self.settings.activate_on_handover {
                raise::to_front(ctx, frame);
            }
            if h.slide {
                self.stop_slide(ctx);
                self.slide_on_open = true;
            }
        }
    }

    /// エクスプローラーから開いたときは、その並び順を裏で読む。
    fn follow_explorer(&mut self, ctx: &egui::Context) {
        if let Some((rx, chosen)) = &self.view_order_rx
            && let Ok(order) = rx.try_recv()
        {
            let chosen = *chosen;
            self.view_order_rx = None;
            match order.filter(|o| o.dir == self.list.dir) {
                Some(order) => self.view_order = Some(Arc::new(order)),
                None if chosen => self.show_toast(ctx, self.i18n.tr("explorer-order-not-found")),
                None => {}
            }
        }
        // 最初の画像を出すのと取り合わないよう、読み込みが落ち着いてから始める。
        if self.is_waiting() || self.editing.is_leaving() || self.list.current().is_none() {
            return;
        }
        let Some((path, foreground)) = self.from_explorer.take() else {
            return;
        };
        let in_folder = path.is_file() && !self.list.is_archive();
        if !cfg!(windows) || !self.settings.explorer_order || !in_folder {
            return;
        }
        self.read_view_order(ctx, path, foreground, false);
    }

    /// `path` のフォルダーを開いているエクスプローラーの並び順を、裏で読み始める。
    /// `chosen` は、メニューで選んだとき（見つからなければ知らせる）。
    fn read_view_order(&mut self, ctx: &egui::Context, path: PathBuf, near: u64, chosen: bool) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::view_order::read(&path, near));
            ctx.request_repaint();
        });
        self.view_order_rx = Some((rx, chosen));
    }

    /// 起動時のファイルを開く。
    fn open_initial(&mut self, ctx: &egui::Context, path: &Path) {
        let from_explorer = self.from_explorer.take();
        self.open_path(ctx, path);
        self.from_explorer = from_explorer;
    }

    fn open_path(&mut self, ctx: &egui::Context, path: &Path) {
        if self.guard(ctx, edit::Pending::Open(path.to_path_buf())) {
            return;
        }
        self.forget_explorer();
        self.thumbs.close_grid();
        self.opening = None;
        if source::is_unsaved(path) {
            self.set_list(FileList::single(path));
            self.request_current(ctx);
            return;
        }
        if FileList::archive_of(path).is_none() {
            self.show_opened(ctx, path, FileList::open(path, &self.list_rules()));
            return;
        }
        let repaint = ctx.clone();
        let opening = Opening::start(path, self.list_rules(), move || repaint.request_repaint());
        // たいていはすぐに終わるので、少しだけ待つ（前の画像をもう1回描いてから替わるのを防ぐ）。
        match opening.wait(OPEN_WAIT) {
            Some(list) => self.show_opened(ctx, path, list),
            None => self.opening = Some(opening),
        }
    }

    /// 書庫を開き終えていれば、表示する。
    fn poll_opening(&mut self, ctx: &egui::Context) {
        if let Some(opening) = &self.opening
            && let Some(list) = opening.wait(Duration::ZERO)
        {
            let path = opening.path.clone();
            self.opening = None;
            self.show_opened(ctx, &path, list);
        }
    }

    /// 一覧を替える。書庫から離れたら、開いてあった書庫のメモリを空ける。
    fn set_list(&mut self, list: FileList) {
        if self.list.is_archive() && !list.is_archive() {
            archive::close_all();
        }
        self.list = list;
        source::keep_unsaved(self.list.current());
        self.visit = history::Visit::default();
    }

    /// 開いた一覧を表示する。
    fn show_opened(&mut self, ctx: &egui::Context, path: &Path, list: std::io::Result<FileList>) {
        match list {
            Ok(list) if list.current().is_some() => {
                self.remember_shown();
                if let Some(slide) = &mut self.slide {
                    slide.root = list.dir.clone();
                }
                self.set_list(list);
                // フォルダーを開いたときの先頭のファイルは、選んだものではないので入れない。
                if source::is_on_disk(path) {
                    self.visit = history::Visit::open(path);
                }
                self.end_dialog = None;
                self.folder_search = None;
                self.request_current(ctx);
                // 書庫の中に、指定されたファイルが無い（先頭のファイルを出している）。
                let current = self.list.current();
                if self.list.is_archive() && path != self.list.dir && current != Some(path) {
                    let file = path.display().to_string();
                    let text = self.i18n.tr_args("history-gone", &[("file", &file)]);
                    self.show_toast(ctx, text);
                }
            }
            Ok(list) if list.is_archive() => {
                let text = self.empty_text(&list);
                self.show_error(ctx, text);
            }
            Err(e) if FileList::archive_of(path).is_some() => {
                let file = path.display().to_string();
                let text = self.load_error(&file, &e.to_string());
                self.show_error(ctx, text);
            }
            _ => {
                let p = path.display().to_string();
                let text = self.i18n.tr_args("error-not-image", &[("path", &p)]);
                self.show_error(ctx, text);
            }
        }
    }

    /// 開けなかった知らせ。今の画像があれば、その上に一時的に出す。
    fn show_error(&mut self, ctx: &egui::Context, text: String) {
        if self.image.is_some() || self.pending_path.is_some() {
            self.show_toast(ctx, text);
        } else {
            self.error = Some(text);
        }
    }

    /// 読めなかった理由の文章。
    fn load_error(&self, file: &str, reason: &str) -> String {
        let known = archive::REASONS
            .contains(&reason)
            .then(|| self.i18n.tr(reason));
        let args = [
            ("file", file),
            ("reason", known.as_deref().unwrap_or(reason)),
        ];
        self.i18n.tr_args("error-load", &args)
    }

    fn list_rules(&self) -> ListRules {
        let random = self.slide.as_ref().is_some_and(|s| s.random);
        ListRules {
            view_order: self.view_order.clone().filter(|_| !random),
            renamed: self.renamed_files(),
            ..self.own_rules()
        }
    }

    /// エクスプローラーの並び順を使わない、アプリ自身の並べ方。
    fn own_rules(&self) -> ListRules {
        let mut rules = self.settings.list_rules(self.random_seed);
        // 自動スライドの間だけのランダムは、設定を変えずに行う。
        if self.slide.as_ref().is_some_and(|s| s.random) {
            rules.sort = SortKey::Random;
            rules.reverse = false;
        }
        rules
    }

    /// ほかの場所を開いたときや、並び順を選んだとき：エクスプローラーの並び順をやめる。
    fn forget_explorer(&mut self) {
        self.from_explorer = None;
        self.view_order = None;
        self.view_order_rx = None;
    }

    /// 今のフォルダーと条件で見張り、変わっていたら一覧に反映する。
    fn follow_folder(&mut self, ctx: &egui::Context) {
        if self.folder_watch.is_none() {
            // 最初の画像を出すのと取り合わないよう、読み込みが落ち着いてから始める。
            if self.list.dir.as_os_str().is_empty() || self.is_waiting() {
                return;
            }
            let repaint = ctx.clone();
            self.folder_watch = Some(FolderWatch::new(move || repaint.request_repaint()));
            self.was_focused = true; // 読んだばかりなので、すぐには読み直さない。
        }
        let target = folder_watch::Target {
            dir: self.list.dir.clone(),
            rules: self.list_rules(),
            watch: self.settings.watch_folder,
        };
        let Some(watch) = &mut self.folder_watch else {
            return;
        };
        watch.set_target(target);
        // 場所によっては、見張れなかったり、変化の知らせが届かなかったりするので、
        // ウィンドウが手前に来たときにも読み直す（裏で行うので、操作は待たせない）。
        let focused = ctx.input(|i| i.focused);
        if focused && !self.was_focused {
            watch.rescan();
        }
        self.was_focused = focused;
        while let Some(scan) = self.folder_watch.as_ref().and_then(FolderWatch::try_recv) {
            self.apply_scan(ctx, scan);
        }
    }

    /// 読み直した一覧に替える。
    fn apply_scan(&mut self, ctx: &egui::Context, scan: Scan) {
        let mut scan = scan;
        let entries = match scan.entries {
            Ok(entries) => entries,
            // フォルダーごと無くなった。
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return, // 一時的に読めないなど。今の一覧のままにする。
        };
        scan.changed.extend(self.list.changed_in(&entries));
        for path in &scan.changed {
            self.pages.forget(path);
            self.thumbs.forget(path);
        }
        // 中身が変わったファイルの先読みは、古いので捨てる。
        self.cache.retain(|p, _| !scan.changed.contains(p));
        self.anim_places.retain(|p, _| !scan.changed.contains(p));
        let old = self.list.current().map(Path::to_path_buf);
        // 自分で削除・移動して、そのまま表示を続けているものは、もう外さない。
        // 編集している画像も、保存できるように残す。
        let keep =
            !self.settings.leave_when_gone || self.list.is_current_gone() || self.editing.is_on();
        let rules = &scan.target.rules;
        match self.list.update(entries, rules, &scan.renames, keep) {
            Updated::Kept => {
                // 書いている途中で開いて読めなかった（途中までだった）ものは、読み直す。
                // ほかのアプリで上書きされたものも、新しい中身を出す。
                let is_old = |p: &PathBuf| {
                    self.error.is_some()
                        || self
                            .image
                            .as_ref()
                            .is_some_and(|img| img.truncated || img.is_outdated(p))
                };
                // 編集している画像は、変えた中身を失わないよう、そのままにする（上書きの前に知らせる）。
                let edited = self.editing.is_on();
                if !edited && old.is_some_and(|p| scan.changed.contains(&p) && is_old(&p)) {
                    self.request_current(ctx);
                }
            }
            Updated::Renamed(new) => self.rename_shown(ctx, old.as_deref(), &new),
            Updated::Moved if self.list.current().is_some() => self.request_current(ctx),
            Updated::Moved => {
                // 1つも無くなった。
                self.clear_image();
                self.error = Some(self.empty_folder_text());
            }
        }
        self.prefetch_neighbors(ctx);
        ctx.request_repaint();
    }

    /// 表示中のファイルの名前が変わった。読み直さずに、覚えている場所だけを直す。
    fn rename_shown(&mut self, ctx: &egui::Context, old: Option<&Path>, new: &Path) {
        if let Some(old) = old {
            self.visit.rename(old, new);
        }
        match &mut self.image {
            Some(img) if Some(img.path.as_path()) == old && self.pending_path.is_none() => {
                img.path = new.to_path_buf();
                if let Some(scaled) = &mut self.scaled {
                    scaled.key.path = new.to_path_buf();
                }
                // 頼んである仕事は、前の名前のものなので頼み直す。
                self.scale_requested = None;
                self.source_requested = None;
            }
            _ => self.request_current(ctx),
        }
    }

    /// 今の一覧で最後に出した画像を、履歴に入れる（直接開いたとき、ほかの場所へ移る前、終わるとき）。
    /// パスワード付きや壊れているなどで、何も出せていなければ入れない。
    fn remember_shown(&mut self) {
        let shown = self.visit.shown().filter(|p| !source::is_unsaved(p));
        if let Some(path) = shown.filter(|p| self.list.contains(p)) {
            let archive = self.list.is_archive().then_some(self.list.dir.as_path());
            history::remember(&mut self.history, path, archive);
        }
        self.sync_history();
    }

    /// 履歴を、保存する設定に写す。
    fn sync_history(&mut self) {
        self.settings.history = if self.settings.save_history {
            self.history.clone()
        } else {
            Vec::new()
        };
    }

    /// 前・次のフォルダーなどを探し始める。`at_last` なら、末尾のファイルを出す。
    fn search_folder(&mut self, ctx: &egui::Context, folder_move: FolderMove, at_last: bool) {
        if self.list.dir.as_os_str().is_empty() {
            return;
        }
        let slide = self.slide.as_mut().filter(|s| s.searching);
        let within = slide
            .filter(|_| self.settings.slide.only_below)
            .map(|s| s.root.clone());
        let repaint = ctx.clone();
        self.end_dialog = None;
        self.opening = None;
        self.folder_search = Some(folder_nav::Search::start(
            self.list.dir.clone(),
            folder_move,
            // ほかのフォルダーには、エクスプローラーの並び順は使えない。
            self.own_rules(),
            at_last,
            within,
            move || repaint.request_repaint(),
        ));
    }

    /// 探していたフォルダーが見つかったら、そこへ移る。
    fn poll_folder_search(&mut self, ctx: &egui::Context) {
        let Some(result) = self.folder_search.as_ref().and_then(|s| s.try_finish()) else {
            return;
        };
        self.folder_search = None;
        let slide = self.slide.as_mut();
        let by_slide = slide.is_some_and(|s| std::mem::take(&mut s.searching));
        let Some(list) = result else {
            if by_slide {
                self.end_slide(ctx);
                return;
            }
            self.show_toast(ctx, self.i18n.tr("folder-not-found"));
            return;
        };
        if self.settings.history_folder_moves {
            self.remember_shown();
        }
        self.forget_explorer();
        self.set_list(list);
        self.direction = 1;
        if self.list.len() > 1 && self.list.index == Some(self.list.len() - 1) {
            self.go_last(); // 漫画モードなら、最後の見開きにする。
        }
        if self.list.current().is_some() {
            self.request_current(ctx);
        } else {
            self.clear_image();
            self.error = Some(self.empty_folder_text());
        }
    }

    fn empty_folder_text(&self) -> String {
        self.empty_text(&self.list)
    }

    fn empty_text(&self, list: &FileList) -> String {
        let dir = &list.dir;
        let name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
        let key = match list.is_archive() {
            true => "error-empty-archive",
            false => "error-empty-folder",
        };
        self.i18n.tr_args(key, &[("name", &name)])
    }

    /// 表示中の画像を片付ける（移った先に画像が無いとき）。
    fn clear_image(&mut self) {
        self.remember_animation();
        self.pending_path = None;
        self.image = None;
        self.scaled = None;
        self.error = None;
        self.follow_shown();
        self.leave_selection();
    }

    fn show_toast(&mut self, ctx: &egui::Context, text: String) {
        self.toast = Some((text, ctx.input(|i| i.time) + TOAST_SECONDS));
        self.toast_of_image = false;
        ctx.request_repaint();
    }

    fn open_history(&mut self, ctx: &egui::Context, i: usize) {
        let Some(file) = self.history.get(i).cloned() else {
            return;
        };
        if source::is_on_disk(&file) {
            self.open_path(ctx, &file);
            return;
        }
        // フォルダーごと見えないときは、外したドライブなどかもしれないので、履歴に残す。
        let place = archive::guess_container(&file).unwrap_or(&file);
        if place.parent().is_some_and(Path::is_dir) {
            self.history.remove(i);
            self.sync_history();
        }
        let name = file.display().to_string();
        let text = self.i18n.tr_args("history-gone", &[("file", &name)]);
        self.show_toast(ctx, text);
    }

    /// しおりのファイルを読む（起動してすぐと、ウィンドウが手前に来たとき）。
    fn follow_bookmarks(&mut self, ctx: &egui::Context) {
        // 最初の画像を出すのと取り合わないよう、読み込みが落ち着いてから読む。
        if self.bookmarks_stale && !self.is_waiting() {
            self.bookmarks.refresh();
            self.bookmarks_stale = false;
        }
        self.bookmarks_stale |= !ctx.input(|i| i.focused);
    }

    fn add_bookmark(&mut self, ctx: &egui::Context) {
        let Some(path) = self.target_file().map(Path::to_path_buf) else {
            return;
        };
        let mut name = self.list.label(&path);
        if self.list.is_archive() {
            let archive = self.list.dir.file_name().unwrap_or_default();
            name = format!("{} › {name}", archive.to_string_lossy());
        }
        match self.bookmarks.add(&path, name.clone()) {
            Ok(added) => {
                let key = match added {
                    true => "bookmark-added",
                    false => "bookmark-moved",
                };
                self.show_toast(ctx, self.i18n.tr_args(key, &[("name", &name)]));
            }
            Err(e) => self.show_bookmark_error(ctx, &e),
        }
    }

    fn show_bookmark_error(&mut self, ctx: &egui::Context, e: &std::io::Error) {
        self.show_toast(ctx, self.bookmark_error(e));
    }

    fn open_bookmark(&mut self, ctx: &egui::Context, path: &Path) {
        if source::is_on_disk(path) {
            self.open_path(ctx, path);
        } else {
            let file = path.display().to_string();
            let text = self.i18n.tr_args("history-gone", &[("file", &file)]);
            self.show_toast(ctx, text);
        }
    }

    fn bookmarks_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.bookmarks_dialog else {
            return;
        };
        let result = match dialog.show(ctx, &self.i18n, self.bookmarks.items()) {
            bookmarks::Outcome::Open => Ok(()),
            bookmarks::Outcome::Close => {
                self.bookmarks_dialog = None;
                Ok(())
            }
            bookmarks::Outcome::Go(path) => {
                self.bookmarks_dialog = None;
                self.open_bookmark(ctx, &path);
                Ok(())
            }
            bookmarks::Outcome::Rename(path, name) => self.bookmarks.set_name(&path, &name),
            bookmarks::Outcome::Remove(path) => self.bookmarks.remove(&path),
        };
        if let Err(e) = result {
            self.show_bookmark_error(ctx, &e);
        }
    }

    fn jump_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.jump_dialog else {
            return;
        };
        let rotate = self.settings.rotate;
        let manga = &self.settings.manga;
        let reversed = manga.is_reversed() && manga.reverse_jump;
        let show_preview = &mut self.settings.jump_preview;
        match dialog.show(ctx, &self.i18n, &self.list, show_preview, rotate, reversed) {
            jump::Outcome::Open => {}
            jump::Outcome::Close => self.jump_dialog = None,
            jump::Outcome::Go(i) => {
                self.jump_dialog = None;
                self.apply(ctx, Action::GoTo(i));
            }
        }
    }

    /// 一覧の最後（`direction` が +1）か最初（-1）に着いていて、それ以上進めない。
    fn reached_end(&mut self, ctx: &egui::Context, direction: isize) {
        if self.list.current().is_none() || self.end_dialog.is_some() {
            return;
        }
        if self.settings.end_sound {
            // キーを押し続けたとき、鳴り続けないようにする。
            let now = ctx.input(|i| i.time);
            if now - self.end_sound_at > END_SOUND_INTERVAL_SECONDS {
                self.end_sound_at = now;
                sound::beep();
            }
        }
        match self.settings.end_action {
            EndAction::Dialog => self.end_dialog = Some(direction),
            EndAction::Stay => {}
            EndAction::Loop => self.go_to_other_end(ctx, direction),
            EndAction::NextFolder => self.go_past_end(ctx, direction),
        }
    }

    /// 次のフォルダーの先頭（前のフォルダーの末尾）に移る。
    fn go_past_end(&mut self, ctx: &egui::Context, direction: isize) {
        if self.folder_search.is_some() {
            return; // キーを押し続けたとき、探し直さない。
        }
        if direction > 0 {
            self.search_folder(ctx, FolderMove::Next, false);
        } else {
            self.search_folder(ctx, FolderMove::Prev, true);
        }
    }

    /// 反対の端のファイルに移る。
    fn go_to_other_end(&mut self, ctx: &egui::Context, direction: isize) {
        let moved = if direction > 0 {
            self.list.go_first()
        } else {
            self.go_last()
        };
        if moved {
            self.request_current(ctx);
        }
    }

    /// 最後のファイル（漫画モードなら、最後の見開き）に移る。
    fn go_last(&mut self) -> bool {
        let last = match self.join_now() {
            Some(join) => self.pages.last(&self.list, &join),
            None => self.list.len().saturating_sub(1),
        };
        self.list.go_to(last)
    }

    /// 前・次のファイルに移る。漫画モードでは、見開きごとに進む。端なら false。
    fn turn_page(&mut self, forward: bool) -> bool {
        let (Some(join), Some(i)) = (self.join_now(), self.list.index) else {
            return self.list.step(if forward { 1 } else { -1 });
        };
        let to = if forward {
            self.pages.next(&self.list, i, &join)
        } else {
            self.pages.prev(&self.list, i, &join)
        };
        to.is_some_and(|to| self.list.go_to(to))
    }

    /// `count` だけ先に進む。端に着いたら、最後のファイル（見開き）で止まる。
    fn skip_forward(&mut self, count: isize) -> bool {
        let before = self.list.index;
        let at_end =
            self.shown_partner().is_some() && before.is_some_and(|i| i + 2 >= self.list.len());
        if at_end || !self.list.step(count) {
            return false;
        }
        if self.list.index == Some(self.list.len() - 1) {
            self.go_last();
        }
        self.list.index != before
    }

    /// 自動スライドを始める。
    fn start_slide(&mut self, ctx: &egui::Context) {
        if self.list.current().is_none() || self.slide.is_some() {
            return;
        }
        let s = &self.settings.slide;
        let enter = s.fullscreen && !self.fullscreen;
        let random = s.random;
        self.slide = Some(Slide::new(self.list.dir.clone(), enter, random));
        if enter {
            self.set_fullscreen(ctx, true);
        }
        if random {
            self.shuffle(ctx);
        }
    }

    /// 起動時の指定（/slide）：最初の画像が出たら、自動スライドを始める。
    fn start_asked_slide(&mut self, ctx: &egui::Context) {
        let opening = self.initial_path.is_some() || self.opening.is_some();
        if self.slide_on_open && !opening && !self.is_waiting() {
            self.slide_on_open = false;
            self.apply(ctx, Action::ToggleSlide);
        }
    }

    /// 自動スライドを止めて、始める前の画面と並び順に戻す。
    fn stop_slide(&mut self, ctx: &egui::Context) {
        let Some(slide) = self.slide.take() else {
            return;
        };
        if slide.searching {
            self.folder_search = None;
        }
        if slide.entered_fullscreen && self.fullscreen {
            self.set_fullscreen(ctx, false);
        }
    }

    /// 今のフォルダーをランダムに並べ直して、先頭から出す。
    fn shuffle(&mut self, ctx: &egui::Context) {
        self.random_seed = random_number();
        self.show_folder(ctx, &self.list.dir.clone());
    }

    /// `dir` の先頭から出す（自動スライドで、最初に戻るとき）。
    fn show_folder(&mut self, ctx: &egui::Context, dir: &Path) {
        match FileList::open(dir, &self.list_rules()) {
            Ok(list) if list.current().is_some() => {
                self.set_list(list);
                self.direction = 1;
                self.request_current(ctx);
            }
            _ => self.stop_slide(ctx),
        }
    }

    /// 自動スライド：時間が来たら次に進む。画像を待っている間や、ダイアログやメニューを
    /// 開いている間は数えない。
    fn advance_slide(&mut self, ctx: &egui::Context) {
        let busy = self.is_waiting()
            || self.is_typing()
            || self.editing.needs_saving(&self.settings.save)
            || self.editing.busy_key().is_some()
            || self.folder_search.is_some()
            || self.files.is_picking()
            || self.thumbs.is_grid_open()
            || egui::Popup::is_any_open(ctx);
        let Some(slide) = &mut self.slide else { return };
        if busy {
            slide.restart();
            return;
        }
        let wait = slide.wait(ctx.input(|i| i.time), &self.settings.slide);
        if wait > 0.0 {
            ctx.request_repaint_after(Duration::from_secs_f64(wait));
            return;
        }
        self.direction = 1;
        if self.turn_page(true) {
            self.request_current(ctx);
        } else if self.settings.slide.next_folder {
            if let Some(slide) = &mut self.slide {
                slide.searching = true;
            }
            self.search_folder(ctx, FolderMove::Next, false);
        } else {
            self.end_slide(ctx);
        }
        ctx.request_repaint();
    }

    /// 自動スライドが、表示する範囲の終わりに着いた。
    fn end_slide(&mut self, ctx: &egui::Context) {
        let Some(slide) = &self.slide else { return };
        let s = &self.settings.slide;
        // ドライブ全体を進むときは、最後のファイルで止まる。
        if !s.repeat || (s.next_folder && !s.only_below) {
            self.stop_slide(ctx);
            self.show_toast(ctx, self.i18n.tr("slide-ended"));
            return;
        }
        let (root, random) = (slide.root.clone(), slide.random);
        if random {
            self.random_seed = random_number();
        }
        if random || s.next_folder {
            self.show_folder(ctx, &root);
        } else if self.list.go_first() {
            self.request_current(ctx);
        }
    }

    fn slide_window(&mut self, ctx: &egui::Context) {
        let Some(draft) = &mut self.slide_dialog else {
            return;
        };
        match slide::show_dialog(ctx, &self.i18n, draft) {
            slide::Outcome::Open => {}
            slide::Outcome::Close => self.slide_dialog = None,
            slide::Outcome::Start => {
                self.settings.slide = draft.clone();
                self.slide_dialog = None;
                self.start_slide(ctx);
            }
        }
    }

    /// 今の設定での、見開きのつなげ方。漫画モードでなければ None。
    fn join_now(&self) -> Option<Join> {
        let fill = theme::palette().canvas;
        self.settings.manga.join(self.settings.rotate, fill)
    }

    /// `i` 番目のファイルと見開きにする、次のファイル。
    fn partner_at(&mut self, i: usize) -> Option<PathBuf> {
        let join = self.join_now()?;
        if !self.pages.is_spread(&self.list, i, &join) {
            return None;
        }
        self.list.path_at(i + 1).map(Path::to_path_buf)
    }

    /// 漫画モードの設定や、次のファイルが変わったら、つなげ直す。
    fn follow_manga(&mut self, ctx: &egui::Context) {
        if self.pages.poll() {
            self.prefetch_neighbors(ctx);
        }
        let join = self.join_now();
        if join != self.join {
            self.join = join;
            self.reload_current(ctx);
            return;
        }
        if join.is_none()
            || self.pending_path.is_some()
            || self.list.is_current_gone()
            || self.editing.is_on()
        {
            return;
        }
        let (Some(i), Some(img)) = (self.list.index, &self.image) else {
            return;
        };
        if self.list.path_at(i) != Some(&img.path) {
            return;
        }
        let shown = img.partner.clone();
        if self.partner_at(i) != shown {
            self.request_current(ctx);
        }
    }

    /// 表示中の見開きの、2つ目のファイル。
    fn shown_partner(&self) -> Option<&Path> {
        let img = self.image.as_ref()?;
        let partner = img.partner.as_deref()?;
        (self.list.current() == Some(&img.path)).then_some(partner)
    }

    /// 表示中のファイルの名前。見開きなら、2つを読む順に並べる。
    fn shown_name(&self, path: &Path, full: bool) -> String {
        let name = |p: &Path| self.list.label(p);
        let mut text = if full && !source::is_unsaved(path) {
            path.display().to_string()
        } else {
            name(path)
        };
        if let Some(partner) = self.shown_partner() {
            text = format!("{text} + {}", name(partner));
        }
        text
    }

    /// 一覧の中の位置（1から）。見開きなら「3-4」。
    fn shown_number(&self, i: usize) -> String {
        match self.shown_partner() {
            Some(_) => format!("{}-{}", i + 1, i + 2),
            None => (i + 1).to_string(),
        }
    }

    /// 一覧の端に着いたときのダイアログ。
    fn end_window(&mut self, ctx: &egui::Context) {
        let Some(direction) = self.end_dialog else {
            return;
        };
        let t = |k: &str| self.i18n.tr(k);
        let (title, text, other, folder, arrow) = if direction > 0 {
            let folder = "end-next-folder";
            (
                "end-title-last",
                "end-text-last",
                "end-go-first",
                folder,
                "↓",
            )
        } else {
            let folder = "end-prev-folder";
            (
                "end-title-first",
                "end-text-first",
                "end-go-last",
                folder,
                "↑",
            )
        };
        let mut open = true;
        let mut go = false;
        let mut go_folder = false;
        let mut close = false;
        egui::Window::new(t(title))
            .id(egui::Id::unique("end-dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .auto_sized()
            .frame(dialog_frame(ctx))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(
                ctx,
                dialog_body(|ui| {
                    ui.label(t(text));
                    ui.add_space(DIALOG_SPACING);
                    dialog::footer(ui, |ui| {
                        go = dialog::button(ui, true, &t(other), "Enter").clicked();
                        go_folder = dialog::button(ui, true, &t(folder), arrow).clicked();
                        close = dialog::button(ui, true, &t("button-close"), "Esc").clicked();
                    });
                }),
            );
        ctx.input_mut(|i| {
            go |= i.consume_key(Modifiers::NONE, Key::Enter);
            let arrow = if direction > 0 {
                Key::ArrowDown
            } else {
                Key::ArrowUp
            };
            go_folder |= i.consume_key(Modifiers::NONE, arrow);
        });
        if go || go_folder || close || !open {
            self.end_dialog = None;
        }
        if go_folder {
            self.go_past_end(ctx, direction);
        }
        if go {
            self.go_to_other_end(ctx, direction);
        }
    }

    fn load_options(&self, ctx: &egui::Context) -> LoadOptions {
        let magnification = if self.settings.interpolate_on_zoom_in {
            egui::TextureFilter::Linear
        } else {
            egui::TextureFilter::Nearest
        };
        LoadOptions {
            max_texture_side: ctx.input(|i| i.max_texture_side),
            texture_options: TextureOptions {
                magnification,
                ..TextureOptions::LINEAR
            },
            animate: self.settings.animate,
            rotate: self.settings.rotate,
            join: self.join_now(),
        }
    }

    /// 表示するファイルを読む。先読みしてあればすぐに出す。
    fn request_current(&mut self, ctx: &egui::Context) {
        self.files.cancel_deferred();
        let Some(path) = self.list.current().map(Path::to_path_buf) else {
            return;
        };
        if let Some(slide) = &mut self.slide {
            slide.restart();
        }
        // 先読みした画像は、ファイルが消えたあとでも出せてしまうので、まだあるかを裏で確かめる。
        if let Some(watch) = &self.folder_watch {
            watch.check(path.clone());
        }
        let partner = self.list.index.and_then(|i| self.partner_at(i));
        let mut cached = self.cache.remove(&path);
        if let Some(stream) = cached.as_mut().and_then(|img| img.stream.as_mut()) {
            stream.wait_ready(Duration::ZERO);
        }
        let cached = cached.filter(|img| {
            if img.partner != partner {
                return false;
            }
            // 先頭への巻き戻しがまだなら、前に見ていたフレームが見えないよう、読み直す。
            if img.start_at == Some(0)
                && img.shown_frame != 0
                && img.stream.as_ref().is_some_and(|s| !s.has_pending())
            {
                return false;
            }
            // 表示領域が変わって縮小が合わなくなり、元の画素も無いものは、粗く見えるので使わずに読む。
            img.source.is_some() || is_prescaled_for(img, &self.prescale_fn(ctx))
        });
        if let Some(img) = cached {
            self.pending_path = None;
            self.show_image(ctx, img);
            return;
        }
        let req = Request {
            start_at: self.start_at(&path, ANIM_SEEK_WAIT),
            path,
            partner,
            options: self.load_options(ctx),
            // 粗い画像から替わる様子を見せないよう、画面用の縮小まで済ませてから出す。
            prescale: Some(self.prescale_fn(ctx)),
            keep_source: true,
        };
        if let Some(result) = self.loader.take_preloaded(ctx, &req) {
            // 起動してすぐ読み始めた画像は、最初の描画に間に合わせる。
            self.finish_current(ctx, req.path, result);
            return;
        }
        self.pending_partner = req.partner.clone();
        self.pending_path = Some(req.path.clone());
        self.loader.request(req);
        // 先読みの依頼も、新しい位置のものに置き換える。
        self.prefetch_neighbors(ctx);
    }

    /// 表示するファイルを読み終えたとき。
    fn finish_current(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        result: Result<LoadedImage, String>,
    ) {
        self.pending_path = None;
        match result {
            Ok(img) => self.show_image(ctx, img),
            Err(_) if source::is_unsaved(&path) => {
                self.clear_image();
                self.error = Some(self.i18n.tr("clipboard-empty"));
            }
            Err(reason) => {
                self.remember_animation();
                self.image = None;
                self.follow_shown();
                self.error = Some(self.load_error(&path.display().to_string(), &reason));
            }
        }
    }

    /// 読み込み条件が変わったとき：先読みを捨てて、表示中のファイルを読み直す。
    fn reload_current(&mut self, ctx: &egui::Context) {
        self.close_adjusting();
        self.remember_animation();
        self.cache.clear();
        if self.editing.is_on() && self.pending_path.is_none() {
            // 編集している画像は、変えた中身から作り直す。
            self.start_step(ctx, edit::Step::Refresh);
            self.prefetch_neighbors(ctx);
            return;
        }
        // 読み直している間も、今の画像は表示したままにする。
        self.request_current(ctx);
    }

    /// アニメーションを途中から始めるなら、そのフレーム。
    fn start_at(&self, path: &Path, wait: Duration) -> Option<StartAt> {
        let place = self.anim_places.get(path)?;
        let frame = place.frame;
        self.settings.anim_resume.then_some(StartAt { frame, wait })
    }

    /// 表示中のアニメーションの、見ていたところを覚える。
    fn remember_animation(&mut self) {
        if let Some(img) = &self.image
            && img.is_animated()
        {
            let place = AnimPlace {
                frame: self.anim_seek.unwrap_or(img.shown_frame),
                paused: self.anim_paused,
            };
            self.anim_places.insert(img.path.clone(), place);
        }
    }

    /// 別の画像に替える前に、見ていたところを覚え、戻ってきたときに出すフレームを用意する。
    fn leave_animation(&mut self) {
        self.remember_animation();
        let Some(img) = &mut self.image else { return };
        let Some(stream) = &img.stream else { return };
        let target = if self.settings.anim_resume {
            // 前へ戻っていたときは、読むスレッドが先に進んでいるので、見ていたところから読み直す。
            (self.anim_history.has_ahead() || self.anim_seek.is_some())
                .then(|| self.anim_seek.unwrap_or(img.shown_frame))
        } else {
            (!stream.is_untouched()).then_some(0)
        };
        if let Some(target) = target {
            img.stream = Some(stream.restart(target));
            img.start_at = Some(target);
        }
    }

    fn show_image(&mut self, ctx: &egui::Context, mut img: LoadedImage) {
        self.adjusting.forget();
        let prescaled = img.prescaled.take();
        let before = self.image.as_ref();
        let before = before.map(|i| (i.path.clone(), (i.width, i.height)));
        if self.image.as_ref().is_some_and(|old| old.path != img.path) {
            self.leave_animation();
        }
        if self.visit.show(&img.path, self.list.is_archive()) {
            self.remember_shown();
        }
        let now = ctx.input(|i| i.time);
        // 途中で切れた画像は、操作を止めずに知らせる（ステータスバーと、画像の上の一時的な表示）。
        if img.truncated || self.toast_of_image {
            self.toast = img.truncated.then(|| {
                let until = now + TOAST_SECONDS;
                (self.i18n.tr("warn-truncated"), until)
            });
        }
        self.toast_of_image = img.truncated;
        self.anim_frame = img.shown_frame;
        self.anim_next = now + img.frames[0].delay.as_secs_f64();
        // 一時停止と、表示したフレームの覚えは画像ごと。
        let place = self.anim_places.remove(&img.path);
        self.anim_paused = self.settings.anim_resume && place.is_some_and(|p| p.paused);
        self.anim_step_pending = false;
        self.anim_seek = None;
        self.anim_resync = false;
        self.anim_history.clear();
        if let Some(target) = img.start_at.take()
            && let Some(stream) = &mut img.stream
        {
            if let Ok(f) = stream.try_next() {
                self.anim_next = now + f.delay.as_secs_f64();
                let shown = ShownFrame::from(f);
                self.anim_history.push(shown.clone());
                Self::put_frame(&mut img, &mut self.anim_frame, shown);
            } else {
                // まだ読めていない：読めしだい、そのフレームに替える。
                self.anim_seek = Some(target);
            }
        }
        if let Some(stream) = &img.stream {
            // 最初のフレーム（戻ってきたときは、最後に出したフレーム）を出した今から数える。
            stream.resume(Instant::now());
        }
        // 同じファイルの読み直し（補間などの設定を変えたとき）なら、倍率と位置はそのままにする。
        // 漫画モードで、同じファイルが見開きになった（1枚に戻った）ときは、別の画像として扱う。
        let shown = self.image.as_ref();
        let same_file = shown.is_some_and(|old| old.path == img.path);
        let reloaded = same_file && shown.is_some_and(|old| old.partner == img.partner);
        if let Some(mut old) = self.image.replace(img)
            && !same_file
            && old.version == 0
        {
            // 戻ったときにすぐ出せるよう、前の画像は先読みとして残す（あとで前後以外は捨てる）。
            old.prescaled = self.scaled.take();
            self.cache.insert(old.path.clone(), old);
        }
        self.follow_shown();
        self.follow_selection(before);
        self.error = None;
        self.wheel_accum = 0.0;
        // 拡大縮小エンジンの結果は前の画像（または回す前の画像）のものなので捨てる。
        // 読み込みのときに画面用の縮小まで済んでいれば、それを使う。
        self.scaled = prescaled;
        self.scale_requested = None;
        self.source_requested = None;
        self.loader.cancel_source();
        if reloaded {
            // 設定を変えて読み直しただけなら、倍率と位置はそのまま。
        } else if self.settings.zoom_lock {
            self.view.reset_keep_zoom();
        } else {
            self.view.reset();
        }
        self.want_window_fit = true;
        self.prefetch_neighbors(ctx);
    }

    /// 同じ大きさの、同じ画像を加工したものと、入れ替える。倍率、位置、選択範囲はそのまま。
    fn swap_shown(&mut self, mut img: LoadedImage) -> Option<LoadedImage> {
        let prescaled = img.prescaled.take();
        let mut old = self.image.replace(img);
        if let Some(old) = &mut old {
            old.prescaled = self.scaled.take();
        }
        self.scaled = prescaled;
        self.scale_requested = None;
        // 読み直している元の画素が届いて、加工したものと入れ替わらないようにする。
        self.source_requested = None;
        self.loader.cancel_source();
        old
    }

    /// 前後のファイルを先読みする。動いている向きの側を先に読む。
    /// すぐ向きを変えても待たせないよう、反対側も同じ枚数だけ用意し、読んだものは範囲を出るまで残す。
    fn prefetch_neighbors(&mut self, ctx: &egui::Context) {
        let Some(i) = self.list.index else { return };
        if !self.image_area.is_positive() {
            return; // 表示領域の大きさが分かってから（最初の描画の終わりに）頼む。
        }
        // 次の画像も同じくらいの大きさとみなして、先読みの枚数を決める。
        let bytes = self
            .image
            .as_ref()
            .map_or(0, |img| img.width as u64 * img.height as u64 * 4);
        let range = prefetch_range(bytes);
        let (places, complete) = match self.join_now() {
            Some(join) => {
                let direction = self.direction;
                self.pages
                    .neighbors(ctx, &self.list, i, &join, range, direction)
            }
            None => {
                let near = neighbor_offsets(self.direction, range);
                (near.filter_map(|d| i.checked_add_signed(d)).collect(), true)
            }
        };
        let neighbors: Vec<(PathBuf, Option<PathBuf>)> = places
            .into_iter()
            .filter_map(|j| Some((self.list.path_at(j)?.to_path_buf(), self.partner_at(j))))
            .collect();
        // 漫画モードで、まだ組み合わせの分からないものがあるうちは、残しておく。
        let old: Vec<_> = self
            .cache
            .extract_if(|p, img| {
                complete && !neighbors.iter().any(|(n, q)| n == p && *q == img.partner)
            })
            .collect();
        if !old.is_empty() {
            // 大きなメモリの解放は時間がかかるので、画面のスレッドでは行わない。
            std::thread::spawn(move || drop(old));
        }
        let options = self.load_options(ctx);
        let prescale = self.prescale_fn(ctx);
        let keep_source = self.keeps_sources();
        let shown = self.image.as_ref().map(|img| &img.path);
        let reqs = neighbors
            .into_iter()
            .filter(|(p, _)| !self.cache.contains_key(p) && Some(p) != shown)
            .map(|(path, partner)| Request {
                start_at: self.start_at(&path, Duration::ZERO),
                path,
                partner,
                options,
                prescale: Some(prescale.clone()),
                keep_source,
            })
            .collect();
        self.loader.prefetch(reqs);
    }

    fn scale_rules(&self, ctx: &egui::Context) -> ScaleRules {
        ScaleRules::new(
            &self.settings,
            self.fullscreen,
            ctx.input(|i| i.max_texture_side) as u32,
            ctx.pixels_per_point(),
        )
    }

    /// 読み込みのスレッドで画面用の拡大縮小まで済ませるための、条件の決め方。
    /// 今の表示領域と倍率で、次の画像を表示したときと同じ計算をする。
    fn prescale_fn(&self, ctx: &egui::Context) -> PrescaleFn {
        let rules = self.scale_rules(ctx);
        let area = self.image_area;
        let fit = self.fit();
        let mut view = self.view;
        if self.settings.zoom_lock {
            view.reset_keep_zoom();
        } else {
            view.reset();
        }
        Arc::new(move |width, height| {
            if !area.is_positive() {
                return None; // まだ一度も描いていない。
            }
            let mut view = view;
            let rect = view.image_rect(vec2(width as f32, height as f32), area, &fit);
            let rect = snap_rect(rect, rules.ppp);
            let params = rules
                .plan((width, height), rect, area, view.manual_zoom.is_some())?
                .params;
            // 等倍で原寸のテクスチャがあれば、それをそのまま描く。
            let same = (params.dst_width, params.dst_height) == (width, height);
            (!same || !loader::uploads_original(width, height, rules.max_side)).then_some(params)
        })
    }

    fn poll_scaler(&mut self) {
        while let Ok(r) = self.scaler.rx.try_recv() {
            if self.scale_requested.as_ref() == Some(&r.key) {
                self.scaled = Some(r);
            } else if self.rescale_requested.as_ref() == Some(&r.key) {
                self.rescale_requested = None;
                if let Some(img) = self.cache.get_mut(&r.key.path) {
                    img.prescaled = Some(r);
                }
            }
        }
    }

    /// 表示中の画像の読み込みか、高画質の縮小を待っている。
    fn is_waiting(&self) -> bool {
        self.pending_path.is_some()
            || self.opening.is_some()
            || (self.scale_requested.is_some()
                && self.scale_requested.as_ref() != self.scaled.as_ref().map(|s| &s.key))
    }

    /// 先読みした画像の、元の画素も残すか。画像に合わせてウィンドウの大きさを変えるモードでは、
    /// 送るたびに表示領域が変わって縮小を作り直すので、残しておく。
    fn keeps_sources(&self) -> bool {
        self.settings.display_mode.resizes_window() && !self.fullscreen
    }

    /// 元の画素を手放した画像を表示したら、拡大などに備えて裏で読み直す。
    fn load_source(&mut self, ctx: &egui::Context) {
        let options = self.load_options(ctx);
        while let Some(resp) = self.loader.try_recv_source() {
            let Some(img) = &mut self.image else { continue };
            // 読めなければ、縮めた段のまま表示する（頼み直さない）。
            if let Ok(source) = resp.result
                && resp.options.same_result(&options)
                && img.path == resp.path
                && img.partner == resp.partner
                && source.dimensions() == (img.width, img.height)
            {
                img.source = Some(Source::Pixels(source));
                ctx.request_repaint();
            }
        }
        if let Some(img) = &self.image
            && img.source.is_none()
            && self.pending_path.is_none()
            && self.source_requested.as_ref() != Some(&img.path)
        {
            self.source_requested = Some(img.path.clone());
            self.loader
                .request_source(img.path.clone(), img.partner.clone(), options, false);
        }
    }

    /// ウィンドウの大きさや設定が変わったら、先読みした画像の縮小も、手が空いたときに作り直す。
    fn refresh_prescaled(&mut self, ctx: &egui::Context) {
        if self.is_waiting() || self.rescale_requested.is_some() || self.cache.is_empty() {
            return;
        }
        // 2枚並べている間だけの表示領域に合わせて、先読みした画像を作り直さない。
        if self.pane.is_some() {
            return;
        }
        let prescale = self.prescale_fn(ctx);
        // 縮小が今の表示に合っていれば、大きい元の画素は手放す（前に表示した画像など）。
        if !self.keeps_sources() {
            let unneeded: Vec<_> = self
                .cache
                .values_mut()
                .filter(|img| {
                    img.source.is_some()
                        && img.stream.is_none()
                        && img.has_large_source()
                        && is_prescaled_for(img, &prescale)
                })
                .filter_map(|img| img.source.take())
                .collect();
            if !unneeded.is_empty() {
                std::thread::spawn(move || drop(unneeded));
            }
        }
        // 縮小が合わなくなり、元の画素も無いものは、変化が落ち着いてから読み直す。
        let now = ctx.input(|i| i.time);
        let mark = prescale(6000, 4000);
        if self.prescale_mark.0 != mark {
            self.prescale_mark = (mark, now);
        }
        let is_stale =
            |img: &LoadedImage| img.source.is_none() && !is_prescaled_for(img, &prescale);
        if self.cache.values().any(is_stale) {
            let wait = self.prescale_mark.1 + PREFETCH_SETTLE_SECONDS - now;
            if wait > 0.0 {
                ctx.request_repaint_after(Duration::from_secs_f64(wait));
            } else {
                self.cache.retain(|_, img| !is_stale(img));
                self.prefetch_neighbors(ctx);
            }
        }
        let job = self.cache.iter().find_map(|(path, img)| {
            if img.stream.is_some() {
                return None;
            }
            let source = img.source.clone()?;
            let params = prescale(img.width, img.height)?;
            let done = img.prescaled.as_ref().map(|s| &s.key.params) == Some(&params);
            (!done).then(|| Job {
                key: ScaleKey {
                    path: path.clone(),
                    version: 0,
                    params,
                },
                source,
            })
        });
        if let Some(job) = job {
            self.rescale_requested = Some(job.key.clone());
            self.scaler.request(job);
        }
    }

    /// 拡大縮小エンジンの結果を、`rect` から `by` ずらした所に描く。まだ無ければ依頼して false を返す（その間は GPU で縮めた段を描く）。
    fn draw_scaled(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: Rect,
        area: Rect,
        by: Vec2,
    ) -> bool {
        let Some(img) = &self.image else { return false };
        // アニメーションの再生中は、GPU で縮めた段を描く（フレームごとに作り直すと間に合わない）。
        if img.stream.is_some() {
            return false;
        }
        let rules = self.scale_rules(ctx);
        let manual = self.view.manual_zoom.is_some();
        let Some(plan) = rules.plan((img.width, img.height), rect, area, manual) else {
            return true; // 見えていない。
        };
        let params = plan.params;
        // 等倍なら、そのまま描く。
        if (params.dst_width, params.dst_height) == (img.width, img.height) && img.base_level == 0 {
            let id = img.frames[0].textures[0].id();
            painter.image(id, rect.translate(by), WHOLE, Color32::WHITE);
            return true;
        }

        // 今の結果が使えるか（同じ大きさ・方式で、見えている範囲を覆っている）。
        if let Some(scaled) = &self.scaled
            && fits(scaled, img, &plan)
        {
            draw_region(painter, scaled, rect.translate(by), rules.ppp);
            return true;
        }

        if self.fast_zoom {
            return false;
        }
        let Some(source) = img.source.clone() else {
            // 元の画素を裏で読み直している。今すぐ要るので急がせる。
            self.loader.hurry_source();
            return false;
        };
        let key = ScaleKey {
            path: img.path.clone(),
            version: img.version,
            params,
        };
        if self.scale_requested.as_ref() != Some(&key) {
            self.scale_requested = Some(key.clone());
            // 表示中の画像の依頼は、待っている作り直しの依頼を追い越す（飛ばされたものは頼み直す）。
            self.rescale_requested = None;
            self.scaler.request(Job { key, source });
        }
        false
    }

    fn poll_loader(&mut self, ctx: &egui::Context) {
        let options = self.load_options(ctx);
        while let Some(resp) = self.loader.try_recv() {
            if !resp.options.same_result(&options) {
                continue; // 条件が変わる前の結果は使わない。
            }
            if let (Ok(img), Some(partner)) = (&resp.result, &resp.partner)
                && img.partner_failed
            {
                self.pages.set_broken(partner);
            }
            let wanted = self.pending_path.as_ref() == Some(&resp.path);
            if wanted && resp.partner != self.pending_partner {
                continue; // 見開きの相手が変わる前の結果。今のものを読んでいる。
            }
            match (wanted, resp.result) {
                (true, result) => self.finish_current(ctx, resp.path, result),
                // 続けて送って読み込みが追いつかないときも、通り過ぎる途中の画像を見せる。
                (false, Ok(img)) if self.is_on_the_way(&resp.path) => self.show_image(ctx, img),
                (false, Ok(img)) if resp.prefetch || self.is_near(&resp.path) => {
                    self.cache.insert(resp.path, img);
                }
                // 離れたファイルの結果や、先読みの失敗は捨てる（表示するときに読み直してエラーを出す）。
                _ => {}
            }
        }
    }

    /// 目的のファイルを読み込み中で、`path` が今の画像と目的の間にあるか。
    fn is_on_the_way(&self, path: &Path) -> bool {
        let (Some(_), Some(target), Some(shown)) =
            (&self.pending_path, self.list.index, self.image.as_ref())
        else {
            return false;
        };
        // 目的の近くだけを探す（フォルダーのファイルが多くても重くならないように）。
        let near = |p: &Path| {
            let lo = target.saturating_sub(ON_THE_WAY_RANGE);
            let hi = (target + ON_THE_WAY_RANGE + 1).min(self.list.len());
            (lo..hi).find(|&j| self.list.path_at(j) == Some(p))
        };
        let Some(at) = near(path) else { return false };
        match near(&shown.path) {
            Some(from) => is_between(from, at, target),
            // 今の画像がもっと後ろに離れている（または別のフォルダー）。来た側のものだけを出す。
            None => (at < target) == (self.direction > 0),
        }
    }

    /// 今の位置の前後（先読みの範囲）にあるか。
    fn is_near(&self, path: &Path) -> bool {
        self.list.index.is_some_and(|i| {
            neighbor_offsets(self.direction, PREFETCH_RANGE)
                .filter_map(|d| i.checked_add_signed(d))
                .any(|j| self.list.path_at(j) == Some(path))
        })
    }

    /// アニメーションを進める。次のフレームは再生しながら読むスレッドから受け取る。
    fn advance_animation(&mut self, ctx: &egui::Context) {
        let keep_time = self.settings.anim_keep_time;
        let Some(img) = &mut self.image else { return };
        let Some(stream) = &mut img.stream else {
            return;
        };
        // 前のフレームへ戻るため、最初から読み直している：目当てのフレームまで読み進める。
        if let Some(target) = self.anim_seek {
            loop {
                match stream.try_next() {
                    Ok(f) => {
                        // ファイルが短くなって、目当てのフレームが無くなっていれば、最初から。
                        let found =
                            f.index == target || stream.total().is_some_and(|n| target >= n);
                        let shown = ShownFrame::from(f);
                        self.anim_history.push(shown.clone());
                        if found {
                            self.anim_seek = None;
                            self.anim_next = ctx.input(|i| i.time) + shown.delay.as_secs_f64();
                            self.anim_resync = true;
                            Self::put_frame(img, &mut self.anim_frame, shown);
                            return;
                        }
                    }
                    Err(false) => return,
                    Err(true) => {
                        self.anim_seek = None;
                        return;
                    }
                }
            }
        }
        if self.adjusting.still().is_some() {
            // 調整の画面で、フレームを止めて見ている。
            self.anim_resync = true;
            return;
        }
        if self.anim_paused {
            // 一時停止中は、頼まれたときだけ1枚進める。
            if self.anim_step_pending
                && let Ok(f) = stream.try_next()
            {
                self.anim_step_pending = false;
                let shown = ShownFrame::from(f);
                self.anim_history.push(shown.clone());
                Self::put_frame(img, &mut self.anim_frame, shown);
            }
            return;
        }
        let now = ctx.input(|i| i.time);
        // 前へ戻ったあとの再生は、覚えているフレームから続ける。
        if self.anim_history.has_ahead() {
            if now - self.anim_next > 1.0 {
                self.anim_next = now;
            }
            if now < self.anim_next {
                ctx.request_repaint_after(Duration::from_secs_f64(self.anim_next - now));
                return;
            }
            if let Some(f) = self.anim_history.forward().cloned() {
                self.anim_next += f.delay.as_secs_f64();
                ctx.request_repaint_after(f.delay);
                self.anim_resync = true;
                Self::put_frame(img, &mut self.anim_frame, f);
            }
            return;
        }
        if std::mem::take(&mut self.anim_resync) {
            stream.resume(Instant::now());
        }
        stream.set_keep_time(keep_time);
        let frame = if keep_time {
            // 時間を優先：出す時刻を過ぎたフレームは飛ばし、今出すべき1枚だけを出す。
            match stream.next_due(Instant::now()) {
                Due::Show(f) => f,
                Due::At(t) => {
                    ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
                    return;
                }
                Due::NotReady => return,
                Due::Finished => {
                    img.stream = None;
                    return;
                }
            }
        } else {
            // 全フレームを表示：読むのが間に合わないときは、そのフレームを待ってから進める。
            // 大きく遅れたら（ウィンドウが隠れていたなど）今から数え直す。
            if now - self.anim_next > 1.0 {
                self.anim_next = now;
            }
            if now < self.anim_next {
                ctx.request_repaint_after(Duration::from_secs_f64(self.anim_next - now));
                return;
            }
            match stream.try_next() {
                Ok(f) => {
                    // 遅れた分だけ再生の基準をずらす（時間を優先に切り替えたら、ここから合わせる）。
                    stream.sync(f.offset, Instant::now());
                    self.anim_next += f.delay.as_secs_f64();
                    ctx.request_repaint_after(Duration::from_secs_f64(
                        (self.anim_next - now).max(0.0),
                    ));
                    f
                }
                // まだ読めていない：読めたらスレッドが描き直しを頼む。
                Err(false) => return,
                // 1枚だけのアニメーションなど、読み終えて止まった。
                Err(true) => {
                    img.stream = None;
                    return;
                }
            }
        };
        let shown = ShownFrame::from(frame);
        self.anim_history.push(shown.clone());
        Self::put_frame(img, &mut self.anim_frame, shown);
        if keep_time {
            // 全フレームを表示に切り替えたときは、ここから数える。
            self.anim_next = ctx.input(|i| i.time) + img.frames[0].delay.as_secs_f64();
            if let Some(t) = img.stream.as_ref().and_then(|s| s.pending_due()) {
                ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
            }
        }
    }

    /// フレームをテクスチャに入れて表示する。
    fn put_frame(img: &mut LoadedImage, anim_frame: &mut usize, frame: ShownFrame) {
        let textures = &mut img.frames[0].textures;
        for (tex, image) in textures.iter_mut().zip(frame.images) {
            tex.set(image, img.texture_options);
        }
        img.frames[0].delay = frame.delay;
        img.shown_frame = frame.index;
        *anim_frame = frame.index;
    }

    /// 一時停止して、1枚進める・戻す。
    fn step_animation(&mut self, ctx: &egui::Context, forward: bool) {
        let Some(img) = &mut self.image else { return };
        let Some(stream) = &img.stream else { return };
        if !img.is_animated() {
            return;
        }
        self.anim_paused = true;
        if self.anim_seek.is_some() {
            return; // 読み直している途中。
        }
        if forward {
            if let Some(f) = self.anim_history.forward().cloned() {
                Self::put_frame(img, &mut self.anim_frame, f);
            } else {
                self.anim_step_pending = true;
            }
        } else if let Some(f) = self.anim_history.back().cloned() {
            Self::put_frame(img, &mut self.anim_frame, f);
        } else {
            // 覚えていないところまで戻る：最初から読み直して、そのフレームまで進める（重い）。
            let target = match (self.anim_frame, img.frame_count()) {
                (0, Some(n)) => n - 1,
                (0, None) => return,
                (i, _) => i - 1,
            };
            img.stream = Some(stream.restart(0));
            self.anim_history.clear();
            self.anim_step_pending = false;
            self.anim_seek = Some(target);
        }
        ctx.request_repaint();
    }

    /// 倍率と置き方を決める条件。
    fn fit(&self) -> Fit {
        Fit {
            // 2枚並べているときも、1枚で見ていた倍率のままにする。
            scale_area: self.pane.map(|_| self.view_area.size()),
            ..fit_of(&self.settings, self.fullscreen)
        }
    }

    /// 表示モードが「ウィンドウを画像に合わせる」などのとき、ウィンドウの大きさを画像に合わせる。
    fn fit_window_to_image(&mut self, ctx: &egui::Context) {
        if !std::mem::take(&mut self.want_window_fit)
            || self.fullscreen
            || self.pane.is_some()
            || !self.settings.display_mode.resizes_window()
        {
            return;
        }
        let Some(size) = self.image_size() else {
            return;
        };
        let (inner, maximized, monitor, outer) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.maximized, v.monitor_size, v.outer_rect)
        });
        if maximized == Some(true) {
            return;
        }
        let Some(inner) = inner else { return };
        let area = self.image_area.size();
        let fit = self.fit();
        let scale = self.view.scale(size, area, &fit);
        // メニューバーやステータスバーなど、画像以外の部分の大きさ。
        let bars = inner.size() - area;
        let mut want = (size * scale).round() + bars;
        if let Some(m) = monitor {
            let frame = outer.map(|o| o.size() - inner.size()).unwrap_or(Vec2::ZERO);
            want = want.min(m - frame - vec2(0.0, TASKBAR_ALLOWANCE));
        }
        let mut min = MIN_AUTO_WINDOW;
        if self.settings.toolbar_min_width && self.settings.show_toolbar {
            min.x = min.x.max(self.toolbar_width(ctx));
        }
        let want = want.max(min);
        if (want - inner.size()).length() > 1.0 {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(want));
            // 大きくしたウィンドウが画面からはみ出すなら、内側へ動かす。
            if let (Some(o), Some(m)) = (outer, monitor) {
                let new_outer = want + (o.size() - inner.size());
                if let Some(p) = view::keep_on_screen(o.min, new_outer, m) {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(p));
                }
            }
        }
    }

    /// 再生の速さの内訳（フレーム番号にマウスを重ねると出る）。遅い原因を確かめるため。
    fn anim_stats_text(&self) -> String {
        let stats = self.image.as_ref().and_then(|i| i.stream.as_ref()?.stats());
        let Some(st) = stats else {
            return self.i18n.tr("anim-stats-none");
        };
        let ms = |d: Duration| format!("{:.1}", d.as_secs_f64() * 1000.0);
        let key = if st.cached {
            "anim-stats-cached"
        } else if st.decode >= st.delay {
            "anim-stats-decode-bound"
        } else if st.prepare >= st.delay {
            "anim-stats-prepare-bound"
        } else {
            "anim-stats-ok"
        };
        format!(
            "{}\n{}",
            self.i18n.tr_args(
                "anim-stats",
                &[
                    ("decode", &ms(st.decode)),
                    ("prepare", &ms(st.prepare)),
                    ("delay", &ms(st.delay)),
                ],
            ),
            self.i18n.tr(key)
        )
    }

    fn image_size(&self) -> Option<Vec2> {
        self.image
            .as_ref()
            .map(|i| vec2(i.width as f32, i.height as f32))
    }

    fn current_scale(&self) -> Option<f32> {
        let size = self.image_size()?;
        Some(self.view.scale(size, self.image_area.size(), &self.fit()))
    }

    fn apply(&mut self, ctx: &egui::Context, action: Action) {
        let reversed = self.settings.manga.is_reversed();
        // 漫画モードで逆になる機能は、ここで向きを決める。
        let action = match action {
            Action::LeftFile if reversed => Action::Next,
            Action::LeftFile => Action::Prev,
            Action::RightFile if reversed => Action::Prev,
            Action::RightFile => Action::Next,
            Action::ScrollReading(ScrollDir::Left, amount) if reversed => {
                Action::Scroll(ScrollDir::Right, amount)
            }
            Action::ScrollReading(ScrollDir::Right, amount) if reversed => {
                Action::Scroll(ScrollDir::Left, amount)
            }
            Action::ScrollReading(dir, amount) => Action::Scroll(dir, amount),
            action => action,
        };
        if self.guard_action(ctx, action) {
            return;
        }
        match action {
            // 上で、ほかの機能に直してある。
            Action::LeftFile | Action::RightFile | Action::ScrollReading(..) => {}
            Action::ShowOpen
            | Action::ShowRename
            | Action::ShowTransfer(_)
            | Action::TransferTo(..)
            | Action::DeleteFile
            | Action::DeleteForever
            | Action::PasteImage
            | Action::OpenWith(_)
            | Action::ShowApps
            | Action::CopyName(_) => self.apply_file_action(ctx, action),
            Action::Edit(_) | Action::Undo | Action::Redo | Action::Save | Action::SaveAs => {
                self.apply_edit_action(ctx, action);
            }
            Action::Adjust(_)
            | Action::ShowResize
            | Action::ShowCanvas
            | Action::ShowRotate
            | Action::ShowLevels
            | Action::ShowBrightness
            | Action::ShowHue
            | Action::ShowSharpen
            | Action::ShowBlur => {
                self.apply_adjust_action(ctx, action);
            }
            Action::ToggleSelect
            | Action::ShowSelect
            | Action::SetSelectUnit(_)
            | Action::Crop
            | Action::Cut
            | Action::CopyImage
            | Action::Paste
            | Action::PasteNew
            | Action::ShowNew
            | Action::CloseImage => self.apply_select_action(ctx, action),
            Action::ShowPrint => self.show_print(ctx),
            Action::NewWindow(what) => self.new_window(ctx, what),
            Action::SetWallpaper(placement) => self.set_wallpaper(ctx, placement),
            Action::RemoveWallpaper => self.remove_wallpaper(ctx),
            Action::ShowSlide if self.slide.is_some() => self.stop_slide(ctx),
            Action::ShowSlide => {
                if self.list.current().is_some() && self.slide_dialog.is_none() {
                    self.slide_dialog = Some(self.settings.slide.clone());
                }
            }
            Action::ToggleSlide if self.slide.is_some() => self.stop_slide(ctx),
            Action::ToggleSlide => self.start_slide(ctx),
            Action::ToggleHoverScroll => {
                self.settings.hover_scroll = !self.settings.hover_scroll;
            }
            Action::ToggleManga => self.settings.manga.on = !self.settings.manga.on,
            Action::SetRightToLeft(on) => {
                self.settings.manga.right_to_left = on;
                self.view.reset_keep_zoom();
            }
            Action::ToggleSingleFirst => {
                let manga = &mut self.settings.manga;
                manga.single_first = !manga.single_first;
            }
            Action::ToggleSingleLandscape => {
                let manga = &mut self.settings.manga;
                manga.single_landscape = !manga.single_landscape;
            }
            Action::Next
            | Action::Prev
            | Action::OneBack
            | Action::OneForward
            | Action::First
            | Action::Last
            | Action::SkipNext
            | Action::SkipPrev
            | Action::RandomFile => {
                let skip = self.settings.skip_count.max(1) as isize;
                // 進む向きと、端で止まったときに知らせるか。
                let (direction, moved, tells_end) = match action {
                    Action::Next => (1, self.turn_page(true), true),
                    Action::Prev => (-1, self.turn_page(false), true),
                    Action::OneForward => (1, self.list.step(1), true),
                    Action::OneBack => (-1, self.list.step(-1), true),
                    Action::SkipNext => (1, self.skip_forward(skip), true),
                    Action::SkipPrev => (-1, self.list.step(-skip), true),
                    Action::First => (-1, self.list.go_first(), false),
                    Action::Last => (1, self.go_last(), false),
                    _ => (1, self.list.go_random(random_number()), false),
                };
                self.direction = direction;
                if moved {
                    self.folder_search = None;
                    self.end_dialog = None;
                    self.request_current(ctx);
                } else if tells_end {
                    self.reached_end(ctx, direction);
                }
            }
            Action::Folder(m) => {
                let s = &self.settings;
                let at_last = match m {
                    FolderMove::Next | FolderMove::NextSibling => false,
                    FolderMove::Prev => !s.prev_folder_first,
                    FolderMove::PrevSibling => !s.prev_sibling_first,
                    FolderMove::Parent => !s.parent_first,
                };
                self.search_folder(ctx, m, at_last);
            }
            Action::ShowJump => {
                if let Some(i) = self.list.index
                    && self.jump_dialog.is_none()
                {
                    self.jump_dialog = Some(JumpDialog::new(ctx, i));
                }
            }
            Action::OpenHistory(i) => self.open_history(ctx, i),
            Action::AddBookmark => self.add_bookmark(ctx),
            Action::ShowBookmarks => {
                if self.bookmarks_dialog.is_none() {
                    self.bookmarks.refresh();
                    let dialog = BookmarksDialog::new(ctx, self.bookmarks.items());
                    self.bookmarks_dialog = Some(dialog);
                }
            }
            Action::OpenBookmark(i) => {
                if let Some(path) = self.bookmarks.items().get(i).map(|b| b.path.clone()) {
                    self.open_bookmark(ctx, &path);
                }
            }
            Action::ClearHistory => {
                self.history.clear();
                self.settings.history.clear();
            }
            Action::Reload => {
                if let Some(path) = self.list.current().map(Path::to_path_buf) {
                    self.cache.remove(&path);
                    self.pages.forget(&path);
                    self.request_current(ctx);
                }
            }
            Action::RefreshList => {
                self.forget_renamed();
                self.thumbs.clear();
                if let Some(watch) = &self.folder_watch {
                    watch.rescan();
                }
            }
            Action::SetSort(sort) => {
                self.forget_explorer();
                self.forget_renamed();
                self.settings.sort = sort;
                if sort == SortKey::Random {
                    // 選ぶたびに並べ直す。
                    self.random_seed = random_number();
                }
            }
            // エクスプローラーには、書庫の中の並び順が無い。
            Action::SortLikeExplorer if self.list.is_archive() => {
                self.show_toast(ctx, self.i18n.tr("explorer-order-not-found"));
            }
            Action::SortLikeExplorer => {
                if let Some(path) = self.list.current().map(Path::to_path_buf) {
                    self.read_view_order(ctx, path, 0, true);
                }
            }
            Action::ToggleSortReverse => {
                self.forget_explorer();
                self.settings.sort_reverse = !self.settings.sort_reverse;
            }
            Action::ToggleSortNatural => {
                self.forget_explorer();
                self.settings.sort_natural = !self.settings.sort_natural;
            }
            Action::ZoomIn | Action::ZoomOut => {
                if let (Some(size), Some(scale)) = (self.image_size(), self.current_scale()) {
                    let up = action == Action::ZoomIn;
                    let st = &self.settings;
                    let new = match st.zoom_step_mode {
                        ZoomStepMode::Table => view::zoom_step(scale, up),
                        ZoomStepMode::Fixed => {
                            view::zoom_step_fixed(scale, up, st.zoom_step_below, st.zoom_step_above)
                        }
                    };
                    let fit = self.fit();
                    self.view
                        .zoom_to(new, Vec2::ZERO, size, self.image_area, &fit);
                    self.want_window_fit = true;
                }
            }
            Action::ToggleOriginalFit => {
                let at_original = self.current_scale() == Some(1.0);
                self.view.reset();
                if !at_original {
                    self.view.manual_zoom = Some(1.0);
                } else if matches!(
                    self.settings.display_mode,
                    DisplayMode::Original | DisplayMode::WindowToImage
                ) {
                    // 表示モードが「そのまま」のときは、ウィンドウに合わせる倍率へ切り替える。
                    if let Some(size) = self.image_size() {
                        let mut fit = self.fit();
                        fit.mode = DisplayMode::FitWindow;
                        self.view.manual_zoom =
                            Some(view::fit_scale(size, self.image_area.size(), &fit));
                    }
                }
                self.want_window_fit = true;
            }
            Action::ToggleFitOriginal => {
                let mut fit = self.fit();
                fit.mode = DisplayMode::FitWindow;
                let is_fit = self.image_size().is_some_and(|size| {
                    let want = view::fit_scale(size, self.image_area.size(), &fit);
                    self.current_scale() == Some(want)
                });
                let next = if is_fit {
                    Action::OriginalSize
                } else {
                    Action::FitToWindow
                };
                self.apply(ctx, next);
            }
            Action::OriginalSize => {
                self.view.reset();
                self.view.manual_zoom = Some(1.0);
                self.want_window_fit = true;
            }
            Action::FitToWindow => {
                self.view.reset();
                // 表示モードが「そのまま」などのときも、ウィンドウに合わせる倍率にする。
                if matches!(
                    self.settings.display_mode,
                    DisplayMode::Original | DisplayMode::WindowToImage
                ) && let Some(size) = self.image_size()
                {
                    let mut fit = self.fit();
                    fit.mode = DisplayMode::FitWindow;
                    self.view.manual_zoom =
                        Some(view::fit_scale(size, self.image_area.size(), &fit));
                }
                self.want_window_fit = true;
            }
            Action::Scroll(dir, amount) => {
                let area = self.image_area.size();
                let step = |len: f32| match amount {
                    ScrollAmount::Small => len / 10.0,
                    ScrollAmount::Half => len / 2.0,
                    ScrollAmount::End => f32::INFINITY,
                    ScrollAmount::Wheel => self.settings.input.wheel_scroll,
                };
                // 画像の位置は描くときに端で止まる。
                match dir {
                    ScrollDir::Up => self.view.pan.y += step(area.y),
                    ScrollDir::Down => self.view.pan.y -= step(area.y),
                    ScrollDir::Left => self.view.pan.x += step(area.x),
                    ScrollDir::Right => self.view.pan.x -= step(area.x),
                }
            }
            Action::ScrollTo(x, y) => {
                let pan = |at: u8| match at {
                    0 => f32::INFINITY,
                    1 => 0.0,
                    _ => f32::NEG_INFINITY,
                };
                self.view.pan = vec2(pan(x), pan(y));
            }
            Action::Popup(menu) => {
                let pointer = ctx.input(|i| i.pointer.hover_pos());
                let pos = pointer.unwrap_or(self.image_area.center());
                self.open_popup(ctx, menu, pos);
            }
            Action::SetDisplayMode(mode) => {
                self.settings.display_mode = mode;
                self.view.reset();
                self.want_window_fit = true;
            }
            Action::SetFitOption(option) => {
                self.settings.fit_option = option;
                self.view.reset();
                self.want_window_fit = true;
            }
            Action::SetRotate(rotate) => {
                self.settings.rotate = rotate;
                // 回した画素を作り直す。
                self.reload_current(ctx);
            }
            Action::GoTo(i) => {
                if self.list.index != Some(i) && self.list.go_to(i) {
                    self.request_current(ctx);
                }
            }
            Action::ToggleInfo => self.info.toggle(),
            Action::ToggleGrid => self.toggle_grid(),
            Action::ToggleStrip => {
                self.settings.thumbnails.strip = !self.settings.thumbnails.strip;
            }
            Action::SetThumbSize(size) => self.settings.thumbnails.size = size,
            Action::ToggleZoomLock => self.settings.zoom_lock = !self.settings.zoom_lock,
            Action::ToggleCenterImage => {
                self.settings.center_image = !self.settings.center_image;
                self.view.reset_keep_zoom();
            }
            Action::ShowZoomDialog => {
                self.zoom_dialog = self.current_scale().map(|s| (s * 100.0).round());
                self.zoom_dialog_opened = true;
            }
            Action::ToggleFullscreen => self.set_fullscreen(ctx, !self.fullscreen),
            Action::LeaveFullscreen => {
                if self.close_adjusting()
                    || self.decline_overwrite()
                    || self.selecting.close_dialog()
                    || self.close_edit_dialog()
                    || self.close_file_dialog()
                {
                } else if self.bookmarks_choice.is_some() {
                    self.bookmarks_choice = None;
                } else if self.end_dialog.is_some() {
                    self.end_dialog = None;
                } else if let Some(dialog) = &mut self.bookmarks_dialog {
                    if !dialog.cancel_rename() {
                        self.bookmarks_dialog = None;
                    }
                } else if self.jump_dialog.is_some() {
                    self.jump_dialog = None;
                } else if self.slide_dialog.is_some() {
                    self.slide_dialog = None;
                } else if self.input_dialog.is_some() {
                    self.input_dialog = None;
                } else if let Some(dialog) = &mut self.settings_dialog {
                    // 検索しているときは、それをやめるだけにする。
                    if !dialog.cancel_search() {
                        self.settings_dialog = None;
                    }
                } else if self.output.print.is_some() {
                    self.output.print = None;
                } else if self.list_dialog.is_some() {
                    self.list_dialog = None;
                } else if self.assoc_dialog.is_some() {
                    self.assoc_dialog = None;
                } else if self.zoom_dialog.is_some() {
                    self.zoom_dialog = None;
                } else if self.fullscreen {
                    self.set_fullscreen(ctx, false);
                }
            }
            Action::ToggleMenuBar => self.settings.show_menu_bar = !self.settings.show_menu_bar,
            Action::WindowRestore => {
                if self.fullscreen {
                    self.set_fullscreen(ctx, false);
                }
                ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
            }
            Action::WindowMinimize => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            Action::WindowMaximize => ctx.send_viewport_cmd(ViewportCommand::Maximized(true)),
            Action::ToggleAlwaysOnTop => {
                self.settings.always_on_top = !self.settings.always_on_top;
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(
                    if self.settings.always_on_top {
                        egui::WindowLevel::AlwaysOnTop
                    } else {
                        egui::WindowLevel::Normal
                    },
                ));
            }
            Action::ToggleCaption => {
                self.settings.show_caption = !self.settings.show_caption;
                ctx.send_viewport_cmd(ViewportCommand::Decorations(self.settings.show_caption));
            }
            Action::ToggleCenterWindow => {
                self.settings.center_window = !self.settings.center_window
            }
            Action::ToggleRestoreState => {
                self.settings.restore_window_state = !self.settings.restore_window_state
            }
            Action::ToggleCaptionFullPath => {
                self.settings.caption_full_path = !self.settings.caption_full_path
            }
            Action::ToggleFilenameFullscreen => {
                self.settings.filename_in_fullscreen = !self.settings.filename_in_fullscreen
            }
            Action::ToggleFilenameNoCaption => {
                self.settings.filename_without_caption = !self.settings.filename_without_caption
            }
            Action::ToggleHideCursor => {
                self.settings.hide_cursor_in_fullscreen = !self.settings.hide_cursor_in_fullscreen
            }
            Action::ToggleStatusBar => {
                self.settings.show_status_bar = !self.settings.show_status_bar
            }
            Action::ToggleInterpolate => {
                self.settings.interpolate_on_zoom_in = !self.settings.interpolate_on_zoom_in;
                // テクスチャの補間方法は作るときに決まるので読み直す。
                self.reload_current(ctx);
            }
            Action::ToggleInterpolateOut => {
                self.settings.interpolate_on_zoom_out = !self.settings.interpolate_on_zoom_out
            }
            Action::ToggleLinearLight => {
                self.settings.linear_light_display = !self.settings.linear_light_display
            }
            Action::SetMethod(slot, m) => slot.set(&mut self.settings, m),
            Action::ToggleToolbar => self.settings.show_toolbar = !self.settings.show_toolbar,
            Action::ToggleScrollBars => {
                self.settings.show_scroll_bars = !self.settings.show_scroll_bars
            }
            Action::ToggleToolbarCenter => {
                self.settings.toolbar_center = !self.settings.toolbar_center
            }
            Action::ToggleToolbarLarge => {
                self.settings.toolbar_large = !self.settings.toolbar_large
            }
            Action::ToggleAutoBars => self.settings.auto_bars = !self.settings.auto_bars,
            Action::ToggleToolbarMinWidth => {
                self.settings.toolbar_min_width = !self.settings.toolbar_min_width
            }
            Action::ToggleAnimPause => {
                if self.image.as_ref().is_some_and(|i| i.is_animated()) {
                    self.anim_paused = !self.anim_paused;
                    self.anim_step_pending = false;
                    if !self.anim_paused {
                        // 止めていた間の分は進めず、今から数え直す。
                        self.anim_next = ctx.input(|i| i.time);
                        self.anim_resync = true;
                    }
                }
            }
            Action::AnimNextFrame => self.step_animation(ctx, true),
            Action::AnimPrevFrame => self.step_animation(ctx, false),
            Action::ToggleAnimKeepTime => {
                self.settings.anim_keep_time = !self.settings.anim_keep_time
            }
            Action::SetAnimResume(on) => {
                self.settings.anim_resume = on;
                // 前後の画像は、前の設定で用意したもの。
                self.cache.retain(|_, img| img.stream.is_none());
                self.prefetch_neighbors(ctx);
            }
            Action::ToggleAnimate => {
                self.settings.animate = !self.settings.animate;
                self.reload_current(ctx);
            }
            Action::SetLanguage(lang) => {
                self.settings.language = lang;
                self.i18n = I18n::new(Language::resolve(lang, self.os_locale.as_deref()));
            }
            Action::SetTheme(theme) => {
                self.settings.theme = theme;
                self.theme.set(ctx, theme);
            }
            Action::ShowHelp => self.open_help(ctx, None),
            Action::ShowInputList => self.list_dialog = Some(ListDialog::new()),
            Action::ShowAbout => {
                self.about_open = true;
                *self.about_error.lock().unwrap() = None;
            }
            Action::ShowSettings => {
                if self.settings_dialog.is_none() {
                    self.settings_dialog = Some(SettingsDialog::new(&self.settings, ctx));
                }
            }
            Action::ShowInput(tab) => match &mut self.input_dialog {
                Some(dialog) => dialog.tab = tab,
                None => self.input_dialog = Some(InputDialog::new(&self.settings.input, tab)),
            },
            Action::ShowAssoc => self.assoc_dialog = Some(AssocDialog::new()),
            // フォルダーを探すのに時間がかかっているときは、それをやめるだけにする。
            Action::Exit if self.selecting.selection.on => self.leave_selection(),
            Action::Exit if self.folder_search.is_some() => self.folder_search = None,
            Action::Exit if self.opening.is_some() => self.opening = None,
            Action::Exit => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }

    /// ダイアログを開いていて、キーをそちらに渡すか。
    fn is_typing(&self) -> bool {
        self.zoom_dialog.is_some()
            || self.files.is_dialog_open()
            || self.editing.is_dialog_open()
            || self.selecting.is_dialog_open()
            || self.adjusting.is_open()
            || self.end_dialog.is_some()
            || self.jump_dialog.is_some()
            || self.bookmarks_dialog.is_some()
            || self.bookmarks_choice.is_some()
            || self.slide_dialog.is_some()
            || self.assoc_dialog.is_some()
            || self.list_dialog.is_some()
            || self.output.print.is_some()
            || self.settings_dialog.is_some()
            || self.input_dialog.is_some()
    }

    /// ウィンドウに重ねられているファイルを、開けそうか。
    /// ファイル操作などのダイアログが出ているときは、ここでは開かないので、何も無いのと同じにする。
    fn drop_state(&self, ctx: &egui::Context) -> drop_zone::State {
        let busy = self.files.is_dialog_open()
            || self.editing.is_dialog_open()
            || self.selecting.is_dialog_open()
            || self.adjusting.is_open()
            || self.bookmarks_choice.is_some();
        let hovered = drop_zone::hovered(ctx).filter(|_| !busy);
        drop_zone::State::of(hovered.as_deref(), |p| {
            is_image_path(p) || archive::is_archive_path(p) || p.is_dir()
        })
    }

    /// ファイルをウィンドウに重ねている間、開けそうかどうかを画像の上に出す。
    fn show_drop_overlay(&self, ui: &egui::Ui, area: Rect) {
        let state = self.drop_state(ui.ctx());
        let text = self.i18n.tr(match state {
            drop_zone::State::Reject => "drop-reject",
            _ => "drop-open",
        });
        drop_zone::overlay(ui.painter(), area, ui.visuals(), state, text);
    }

    /// 押されたキーに割り当てられた機能（割り当ては keymap.rs）。
    fn keyboard_actions(&mut self, ctx: &egui::Context) -> Vec<Action> {
        let typing = self.is_typing();
        let menu_open = egui::Popup::is_any_open(ctx);
        let capturing = self.input_dialog.as_ref().is_some_and(|d| d.is_capturing());
        os_input::set_enabled(!typing || capturing);

        let mut actions = Vec::new();
        let mut pressed = Vec::new();
        for input in os_input::take() {
            match input {
                OsInput::Key(b) => {
                    pressed.push(Shortcut::new(b, ctx.input(|i| i.modifiers)));
                }
                OsInput::FramePrev if !typing => actions.push(Action::Prev),
                OsInput::FrameNext if !typing => actions.push(Action::Next),
                OsInput::FramePrev | OsInput::FrameNext => {}
            }
        }
        // サムネイルの一覧では、矢印などで選ぶ。
        if self.thumbs.is_grid_open() && !typing && !menu_open {
            ctx.input_mut(|i| {
                i.events.retain(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.is_none() => !self.grid_key(*key, &mut actions),
                    _ => true,
                });
            });
        }
        let keymap = &self.keymap;
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = e
                else {
                    return true;
                };
                if capturing {
                    pressed.push(Shortcut::new(os_input::button(*key), *modifiers));
                    return false;
                }
                // メニューを開いている間は、矢印や Esc をメニューに渡す。
                if menu_open {
                    return true;
                }
                // ダイアログに入力している間は、Esc でダイアログだけを閉じる。
                if typing {
                    if *key == Key::Escape {
                        actions.push(Action::LeaveFullscreen);
                    }
                    return *key != Key::Escape;
                }
                let shortcut = Shortcut::new(os_input::button(*key), *modifiers);
                match keymap.action(shortcut) {
                    Some(a) => {
                        if !repeat || repeats(a) {
                            actions.push(a);
                        }
                        false
                    }
                    None => true,
                }
            });
        });
        clipboard_events(ctx, cfg!(windows));
        if capturing {
            // 修飾キーだけのものは飛ばして、組み合わせのキーを待つ。
            let key = pressed.into_iter().find(|k| k.is_usable());
            if let (Some(dialog), Some(key)) = (&mut self.input_dialog, key) {
                dialog.capture(key, &self.i18n);
            }
        } else if !typing && !menu_open {
            actions.extend(pressed.iter().filter_map(|k| self.keymap.action(*k)));
        }
        actions
    }

    /// 文字の後ろに、その機能のキーを添える。
    fn with_key(&self, text: String, action: Action) -> String {
        match self.keymap.label(action) {
            "" => text,
            key => format!("{text}  ({key})"),
        }
    }

    fn menu_bar(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::MenuBar::new().ui(ui, |ui| {
            theme::menu_bar_colors(ui);
            for menu in Menu::TOP {
                self.submenu(ui, menu, actions);
            }
        });
    }

    /// 右クリックなどで、カーソルの位置に出すメニュー。
    fn show_popup_menu(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some((menu, pos)) = self.popup_menu else {
            return;
        };
        let layer = egui::LayerId::background();
        egui::Popup::new(popup_id(), ctx.clone(), pos, layer)
            .kind(egui::PopupKind::Menu)
            .layout(egui::Layout::top_down_justified(egui::Align::Min))
            .style(egui::containers::menu::menu_style)
            .gap(0.0)
            .open_memory(None)
            .show(|ui| {
                let before = actions.len();
                self.menu_items(ui, menu, actions);
                // キーで選んだときは、クリックのようには閉じてくれない。
                if actions.len() > before {
                    egui::Popup::close_id(ctx, popup_id());
                }
            });
        if !egui::Popup::is_id_open(ctx, popup_id()) {
            self.popup_menu = None;
        }
    }

    fn submenu(&self, ui: &mut egui::Ui, menu: Menu, actions: &mut Vec<Action>) {
        ui.menu_button(self.i18n.tr(menu.label()), |ui| {
            self.menu_items(ui, menu, actions);
        });
    }

    /// メニューの中身。メニューバーと右クリックメニューで同じものを使う。
    fn menu_items(&self, ui: &mut egui::Ui, menu: Menu, actions: &mut Vec<Action>) {
        theme::menu_colors(ui);
        let t = |k: &str| self.i18n.tr(k);
        let s = &self.settings;
        // 項目。キーがあれば右に添える。
        let button = |key: &str, action: Action| {
            egui::Button::new(t(key)).shortcut_text(self.keymap.label(action).to_owned())
        };
        let item = |ui: &mut egui::Ui, actions: &mut Vec<Action>, key: &str, action, usable| {
            if ui.add_enabled(usable, button(key, action)).clicked() {
                actions.push(action);
            }
        };
        // オン・オフの項目。
        let check = |ui: &mut egui::Ui, on: bool, key: &str, action: Action| {
            let shortcut = self.keymap.label(action);
            theme::menu_choice(ui, |ui| {
                let mut text = egui::Atoms::new(t(key));
                if !shortcut.is_empty() {
                    // ほかの項目と同じように、キーを右の端に寄せる。
                    text.push_right(egui::Atom::grow());
                    text.push_right(egui::RichText::new(shortcut).weak());
                }
                ui.checkbox(&mut on.clone(), text)
            })
        };
        match menu {
            Menu::Root => {
                for menu in Menu::TOP {
                    self.submenu(ui, menu, actions);
                }
            }
            Menu::File => {
                if ui.add(button("menu-file-open", Action::ShowOpen)).clicked() {
                    actions.push(Action::ShowOpen);
                }
                if ui
                    .add(button("menu-paste-image", Action::PasteImage))
                    .clicked()
                {
                    actions.push(Action::PasteImage);
                }
                self.submenu(ui, Menu::NewWindow, actions);
                self.submenu(ui, Menu::History, actions);
                self.submenu(ui, Menu::Bookmarks, actions);
                self.submenu(ui, Menu::OpenWith, actions);
                let reload = button("menu-file-reload", Action::Reload);
                if ui
                    .add_enabled(self.list.current().is_some(), reload)
                    .clicked()
                {
                    actions.push(Action::Reload);
                }
                ui.separator();
                for (key, action) in [
                    ("menu-file-save", Action::Save),
                    ("menu-file-save-as", Action::SaveAs),
                ] {
                    if ui
                        .add_enabled(self.can_edit(), button(key, action))
                        .clicked()
                    {
                        actions.push(action);
                    }
                }
                ui.separator();
                let has_target = self.target_file().is_some();
                for (key, action) in [
                    ("menu-file-rename", Action::ShowRename),
                    ("menu-file-move", Action::ShowTransfer(Transfer::Move)),
                    ("menu-file-copy", Action::ShowTransfer(Transfer::Copy)),
                    ("menu-file-delete", Action::DeleteFile),
                ] {
                    // 書庫の中のファイルにできるのは、コピーだけ。
                    let copies = action == Action::ShowTransfer(Transfer::Copy);
                    let usable = has_target && (copies || !self.list.is_archive());
                    let item = ui.add_enabled(usable, button(key, action));
                    if item.clicked() {
                        actions.push(action);
                    }
                    if has_target && !usable {
                        item.on_disabled_hover_text(t("archive-read-only"));
                    }
                }
                ui.separator();
                let print = button("menu-print", Action::ShowPrint);
                if ui.add_enabled(self.image.is_some(), print).clicked() {
                    actions.push(Action::ShowPrint);
                }
                ui.separator();
                if ui.add(button("menu-file-exit", Action::Exit)).clicked() {
                    actions.push(Action::Exit);
                }
            }
            Menu::NewWindow => {
                for (what, key) in NewWindow::ALL {
                    let action = Action::NewWindow(what);
                    let usable = match what {
                        NewWindow::Blank => true,
                        NewWindow::SameFile => self.target_file().is_some(),
                        NewWindow::SendImage => self.image.is_some(),
                    };
                    if ui.add_enabled(usable, button(key, action)).clicked() {
                        actions.push(action);
                    }
                }
            }
            Menu::OpenWith => {
                let has_target = self.target_file().is_some();
                let apps = self.registered_apps();
                let mut separated = true;
                for (i, app) in apps.iter().enumerate().filter(|(_, a)| !a.name.is_empty()) {
                    let action = Action::OpenWith(i as u8);
                    let key = self.keymap.label(action).to_owned();
                    let item = egui::Button::new(&app.name).shortcut_text(key);
                    let usable = has_target || !app.needs_file();
                    if ui.add_enabled(usable, item).clicked() {
                        actions.push(action);
                    }
                    separated = app.separator;
                    if separated {
                        ui.separator();
                    }
                }
                if !separated {
                    ui.separator();
                }
                if ui
                    .add(button("menu-app-settings", Action::ShowApps))
                    .clicked()
                {
                    actions.push(Action::ShowApps);
                }
            }
            Menu::Thumbnails => {
                let grid = Action::ToggleGrid;
                if check(ui, self.thumbs.is_grid_open(), "menu-thumb-grid", grid).clicked() {
                    actions.push(grid);
                }
                let strip = Action::ToggleStrip;
                if check(ui, s.thumbnails.strip, "menu-thumb-strip", strip).clicked() {
                    actions.push(strip);
                }
                ui.separator();
                for (size, key) in ThumbSize::ALL {
                    if theme::menu_choice(ui, |ui| ui.radio(s.thumbnails.size == size, t(key)))
                        .clicked()
                    {
                        actions.push(Action::SetThumbSize(size));
                    }
                }
            }
            Menu::Edit => {
                for (key, action, usable) in [
                    ("menu-edit-undo", Action::Undo, self.editing.can_undo()),
                    ("menu-edit-redo", Action::Redo, self.editing.can_redo()),
                ] {
                    if ui.add_enabled(usable, button(key, action)).clicked() {
                        actions.push(action);
                    }
                }
                ui.separator();
                let select = Action::ToggleSelect;
                let on = self.selecting.selection.on;
                let usable = self.can_edit() && !self.fullscreen;
                ui.add_enabled_ui(usable, |ui| {
                    if check(ui, on, "menu-edit-select", select).clicked() {
                        actions.push(select);
                    }
                });
                let area = self.selected().is_some() && self.can_edit();
                let dialog = Action::ShowSelect;
                item(ui, actions, "menu-edit-select-dialog", dialog, usable);
                self.submenu(ui, Menu::SelectUnit, actions);
                ui.separator();
                let shown = self.can_edit();
                let new = self.can_open_new();
                for (key, action, usable) in [
                    ("menu-edit-cut", Action::Cut, area),
                    ("menu-edit-copy", Action::CopyImage, shown),
                    ("menu-edit-paste", Action::Paste, new),
                    ("menu-edit-crop", Action::Crop, area),
                ] {
                    item(ui, actions, key, action, usable);
                }
                ui.separator();
                let any = self.list.current().is_some() || self.image.is_some();
                for (key, action, usable) in [
                    ("menu-edit-new", Action::ShowNew, new),
                    ("menu-edit-paste-new", Action::PasteNew, new),
                    ("menu-edit-close", Action::CloseImage, any),
                ] {
                    item(ui, actions, key, action, usable);
                }
                ui.separator();
                self.submenu(ui, Menu::CopyName, actions);
            }
            Menu::SelectUnit => {
                for unit in Unit::ALL {
                    let text = match unit {
                        Unit::Free => t("select-unit-free"),
                        Unit::Square(n) => format!("{n} × {n}"),
                        Unit::Custom => t("select-unit-custom"),
                    };
                    if theme::menu_choice(ui, |ui| ui.radio(s.select.unit == unit, text)).clicked()
                    {
                        actions.push(Action::SetSelectUnit(unit));
                    }
                }
            }
            Menu::Image => {
                for quick in [
                    Quick::TurnLeft,
                    Quick::TurnRight,
                    Quick::FlipVertical,
                    Quick::FlipHorizontal,
                ] {
                    let action = Action::Edit(quick);
                    let item = button(quick.label(), action);
                    if ui.add_enabled(self.can_edit(), item).clicked() {
                        actions.push(action);
                    }
                }
                let preset = |p: Preset| (p.label(), Action::Adjust(p), false);
                for (key, action, separated) in [
                    ("menu-image-rotate", Action::ShowRotate, false),
                    ("menu-image-resize", Action::ShowResize, true),
                    ("menu-image-canvas", Action::ShowCanvas, false),
                    (
                        Preset::AutoContrast.label(),
                        Action::Adjust(Preset::AutoContrast),
                        true,
                    ),
                    preset(Preset::AutoLevels),
                    ("menu-image-levels", Action::ShowLevels, false),
                    ("menu-image-brightness", Action::ShowBrightness, false),
                    ("menu-image-hue", Action::ShowHue, false),
                    preset(Preset::Invert),
                    preset(Preset::Gray),
                ] {
                    if separated {
                        ui.separator();
                    }
                    if ui
                        .add_enabled(self.can_edit(), button(key, action))
                        .clicked()
                    {
                        actions.push(action);
                    }
                }
                ui.separator();
                ui.add_enabled_ui(self.can_edit(), |ui| {
                    self.submenu(ui, Menu::Sharpness, actions);
                });
            }
            Menu::Sharpness => {
                for (key, action) in [
                    Preset::SharpenWeak,
                    Preset::SharpenStrong,
                    Preset::SharpenEdges,
                ]
                .map(|p| (p.label(), Action::Adjust(p)))
                .into_iter()
                .chain([("menu-image-sharpen", Action::ShowSharpen)])
                {
                    item(ui, actions, key, action, self.can_edit());
                }
                ui.separator();
                for (key, action) in [Preset::BlurWeak, Preset::BlurStrong, Preset::BlurSoft]
                    .map(|p| (p.label(), Action::Adjust(p)))
                    .into_iter()
                    .chain([("menu-image-blur", Action::ShowBlur)])
                {
                    item(ui, actions, key, action, self.can_edit());
                }
            }
            Menu::CopyName => {
                let has_target = self.target_file().is_some();
                for (kind, key) in NameKind::ALL {
                    let action = Action::CopyName(kind);
                    if ui.add_enabled(has_target, button(key, action)).clicked() {
                        actions.push(action);
                    }
                }
            }
            Menu::History => {
                if self.history.is_empty() {
                    ui.add_enabled(false, egui::Button::new(t("history-empty")));
                }
                for (i, file) in self.history.iter().enumerate() {
                    let archive = archive::guess_container(file);
                    let dir = archive.unwrap_or(file).parent().unwrap_or(file);
                    let name = history::short_name(file, HISTORY_LABEL_CHARS);
                    let dir = history::shorten(dir, HISTORY_LABEL_CHARS);
                    let button = egui::Button::new(name).shortcut_text(dir);
                    let response = ui.add(button).on_hover_text(file.display().to_string());
                    if response.clicked() {
                        actions.push(Action::OpenHistory(i));
                    }
                }
                ui.separator();
                let clear = egui::Button::new(t("history-clear"));
                if ui.add_enabled(!self.history.is_empty(), clear).clicked() {
                    actions.push(Action::ClearHistory);
                }
            }
            Menu::Bookmarks => {
                let add = button("menu-bookmark-add", Action::AddBookmark);
                if ui.add_enabled(self.target_file().is_some(), add).clicked() {
                    actions.push(Action::AddBookmark);
                }
                let list = button("menu-bookmark-list", Action::ShowBookmarks);
                if ui.add(list).clicked() {
                    actions.push(Action::ShowBookmarks);
                }
                let items = self.bookmarks.items().iter().take(MENU_BOOKMARKS);
                for (i, item) in items.enumerate() {
                    if i == 0 {
                        ui.separator();
                    }
                    let name = history::short(&item.name, HISTORY_LABEL_CHARS);
                    let path = item.path.display().to_string();
                    if ui.button(name).on_hover_text(path).clicked() {
                        actions.push(Action::OpenBookmark(i));
                    }
                }
            }
            Menu::View => {
                for (key, action) in [
                    ("menu-view-fullscreen", Action::ToggleFullscreen),
                    ("menu-view-original-size", Action::OriginalSize),
                    ("menu-view-fit-to-window", Action::FitToWindow),
                ] {
                    if ui.add(button(key, action)).clicked() {
                        actions.push(action);
                    }
                }
                self.submenu(ui, Menu::Zoom, actions);
                ui.separator();
                for menu in [
                    Menu::DisplayOption,
                    Menu::FitOption,
                    Menu::RotateOption,
                    Menu::Quality,
                    Menu::Animation,
                ] {
                    self.submenu(ui, menu, actions);
                }
                ui.separator();
                self.submenu(ui, Menu::Manga, actions);
                self.submenu(ui, Menu::Thumbnails, actions);
                let info = Action::ToggleInfo;
                if check(ui, self.info.is_open(), "menu-image-info", info).clicked() {
                    actions.push(info);
                }
                let hover = Action::ToggleHoverScroll;
                if check(ui, s.hover_scroll, "menu-view-hover-scroll", hover).clicked() {
                    actions.push(hover);
                }
                ui.separator();
                self.submenu(ui, Menu::Bars, actions);
                self.submenu(ui, Menu::Window, actions);
            }
            Menu::Zoom => {
                for (key, action) in [
                    ("menu-view-zoom-in", Action::ZoomIn),
                    ("menu-view-zoom-out", Action::ZoomOut),
                    ("menu-view-zoom-dialog", Action::ShowZoomDialog),
                ] {
                    if ui.add(button(key, action)).clicked() {
                        actions.push(action);
                    }
                }
                ui.separator();
                let lock = Action::ToggleZoomLock;
                if check(ui, s.zoom_lock, "menu-view-zoom-lock", lock).clicked() {
                    actions.push(lock);
                }
            }
            Menu::Quality => {
                for (on, key, action) in [
                    (
                        s.interpolate_on_zoom_in,
                        "menu-view-interpolate",
                        Action::ToggleInterpolate,
                    ),
                    (
                        s.interpolate_on_zoom_out,
                        "menu-view-interpolate-out",
                        Action::ToggleInterpolateOut,
                    ),
                ] {
                    if check(ui, on, key, action).clicked() {
                        actions.push(action);
                    }
                }
                ui.separator();
                // 奥へ何段も開かずに済むよう、拡大縮小の方式はここに並べる。
                self.menu_items(ui, Menu::Method, actions);
            }
            Menu::Bars => {
                for (on, key, action) in [
                    (s.show_menu_bar, "menu-view-menu-bar", Action::ToggleMenuBar),
                    (
                        s.show_status_bar,
                        "menu-view-status-bar",
                        Action::ToggleStatusBar,
                    ),
                    (s.show_toolbar, "menu-view-toolbar", Action::ToggleToolbar),
                    (
                        s.show_scroll_bars,
                        "menu-view-scroll-bars",
                        Action::ToggleScrollBars,
                    ),
                ] {
                    if check(ui, on, key, action).clicked() {
                        actions.push(action);
                    }
                }
                ui.separator();
                // ツールバーとステータスバーの両方に効くので、ツールバーのオプションには入れない。
                let auto = Action::ToggleAutoBars;
                if check(ui, s.auto_bars, "menu-toolbar-auto", auto).clicked() {
                    actions.push(auto);
                }
                self.submenu(ui, Menu::ToolbarOption, actions);
            }
            Menu::DisplayOption => {
                for (mode, key) in DisplayMode::ALL {
                    if theme::menu_choice(ui, |ui| ui.radio(s.display_mode == mode, t(key)))
                        .clicked()
                    {
                        actions.push(Action::SetDisplayMode(mode));
                    }
                }
            }
            Menu::FitOption => {
                for (option, key) in FitOption::ALL {
                    if theme::menu_choice(ui, |ui| ui.radio(s.fit_option == option, t(key)))
                        .clicked()
                    {
                        actions.push(Action::SetFitOption(option));
                    }
                }
                ui.separator();
                let center = Action::ToggleCenterImage;
                if check(ui, s.center_image, "menu-view-center-image", center).clicked() {
                    actions.push(center);
                }
            }
            Menu::RotateOption => {
                for (rotate, key) in RotateOption::ALL {
                    if theme::menu_choice(ui, |ui| ui.radio(s.rotate == rotate, t(key))).clicked() {
                        actions.push(Action::SetRotate(rotate));
                    }
                }
            }
            Menu::Manga => {
                let manga = Action::ToggleManga;
                if check(ui, s.manga.on, "menu-view-manga", manga).clicked() {
                    actions.push(manga);
                }
                ui.separator();
                for (key, action) in [
                    ("menu-manga-one-back", Action::OneBack),
                    ("menu-manga-one-forward", Action::OneForward),
                ] {
                    if ui.add(button(key, action)).clicked() {
                        actions.push(action);
                    }
                }
                ui.separator();
                for (on, key) in [
                    (true, "menu-manga-right-to-left"),
                    (false, "menu-manga-left-to-right"),
                ] {
                    if theme::menu_choice(ui, |ui| ui.radio(s.manga.right_to_left == on, t(key)))
                        .clicked()
                    {
                        actions.push(Action::SetRightToLeft(on));
                    }
                }
                ui.separator();
                let single = Action::ToggleSingleLandscape;
                let on = s.manga.single_landscape;
                if check(ui, on, "menu-manga-single-landscape", single).clicked() {
                    actions.push(single);
                }
                let first = Action::ToggleSingleFirst;
                let on = s.manga.single_first;
                if check(ui, on, "menu-manga-single-first", first)
                    .on_hover_text(t("menu-manga-single-first-note"))
                    .clicked()
                {
                    actions.push(first);
                }
            }
            Menu::Method => {
                for (slot, key) in MethodSlot::ALL {
                    ui.menu_button(t(key), |ui| {
                        theme::menu_colors(ui);
                        let current = slot.get(s);
                        for m in Method::ALL {
                            if theme::menu_choice(ui, |ui| ui.radio(current == m, m.label()))
                                .clicked()
                            {
                                actions.push(Action::SetMethod(slot, m));
                            }
                        }
                    });
                }
                ui.separator();
                let linear = Action::ToggleLinearLight;
                let on = s.linear_light_display;
                if check(ui, on, "menu-method-linear-light", linear).clicked() {
                    actions.push(linear);
                }
            }
            Menu::Animation => {
                let animated = self.image.as_ref().is_some_and(|i| i.is_animated());
                ui.add_enabled_ui(animated, |ui| {
                    let pause = Action::ToggleAnimPause;
                    if check(ui, self.anim_paused, "menu-anim-pause", pause).clicked() {
                        actions.push(pause);
                    }
                    for (key, action) in [
                        ("menu-anim-next-frame", Action::AnimNextFrame),
                        ("menu-anim-prev-frame", Action::AnimPrevFrame),
                    ] {
                        if ui.add(button(key, action)).clicked() {
                            actions.push(action);
                        }
                    }
                });
                ui.separator();
                if check(ui, s.animate, "menu-view-animate", Action::ToggleAnimate).clicked() {
                    actions.push(Action::ToggleAnimate);
                }
                let keep = Action::ToggleAnimKeepTime;
                if check(ui, s.anim_keep_time, "menu-view-anim-keep-time", keep)
                    .on_hover_text(t("menu-view-anim-keep-time-tip"))
                    .clicked()
                {
                    actions.push(keep);
                }
                ui.separator();
                for (on, key) in [
                    (false, "menu-view-anim-from-start"),
                    (true, "menu-view-anim-resume"),
                ] {
                    let action = Action::SetAnimResume(on);
                    let mut item = check(ui, s.anim_resume == on, key, action);
                    if on {
                        item = item.on_hover_text(t("menu-view-anim-resume-tip"));
                    }
                    if item.clicked() {
                        actions.push(action);
                    }
                }
            }
            Menu::ToolbarOption => {
                for (on, key, action) in [
                    (
                        s.toolbar_center,
                        "menu-toolbar-center",
                        Action::ToggleToolbarCenter,
                    ),
                    (
                        s.toolbar_large,
                        "menu-toolbar-large",
                        Action::ToggleToolbarLarge,
                    ),
                    (
                        s.toolbar_min_width,
                        "menu-toolbar-min-width",
                        Action::ToggleToolbarMinWidth,
                    ),
                ] {
                    if check(ui, on, key, action).clicked() {
                        actions.push(action);
                    }
                }
            }
            Menu::Window => {
                for (key, action) in [
                    ("menu-window-restore", Action::WindowRestore),
                    ("menu-window-minimize", Action::WindowMinimize),
                    ("menu-window-maximize", Action::WindowMaximize),
                ] {
                    if ui.add(button(key, action)).clicked() {
                        actions.push(action);
                    }
                }
                ui.separator();
                for (on, key, action) in [
                    (
                        s.always_on_top,
                        "menu-window-on-top",
                        Action::ToggleAlwaysOnTop,
                    ),
                    (s.show_caption, "menu-window-caption", Action::ToggleCaption),
                    (
                        s.caption_full_path,
                        "menu-window-full-path",
                        Action::ToggleCaptionFullPath,
                    ),
                    (
                        s.filename_in_fullscreen,
                        "menu-window-name-fullscreen",
                        Action::ToggleFilenameFullscreen,
                    ),
                    (
                        s.filename_without_caption,
                        "menu-window-name-no-caption",
                        Action::ToggleFilenameNoCaption,
                    ),
                    (
                        s.hide_cursor_in_fullscreen,
                        "menu-window-hide-cursor",
                        Action::ToggleHideCursor,
                    ),
                    (
                        s.center_window,
                        "menu-window-center",
                        Action::ToggleCenterWindow,
                    ),
                    (
                        s.restore_window_state,
                        "menu-window-restore-state",
                        Action::ToggleRestoreState,
                    ),
                ] {
                    if check(ui, on, key, action).clicked() {
                        actions.push(action);
                    }
                }
            }
            Menu::List => {
                let slide = if self.slide.is_some() {
                    "menu-list-slide-stop"
                } else {
                    "menu-list-slide"
                };
                for (key, action) in [
                    ("menu-list-prev", Action::Prev),
                    ("menu-list-next", Action::Next),
                    ("menu-list-skip-prev", Action::SkipPrev),
                    ("menu-list-skip-next", Action::SkipNext),
                    ("menu-list-first", Action::First),
                    ("menu-list-last", Action::Last),
                    ("menu-list-prev-folder", Action::Folder(FolderMove::Prev)),
                    ("menu-list-next-folder", Action::Folder(FolderMove::Next)),
                    (
                        "menu-list-prev-sibling",
                        Action::Folder(FolderMove::PrevSibling),
                    ),
                    (
                        "menu-list-next-sibling",
                        Action::Folder(FolderMove::NextSibling),
                    ),
                    ("menu-list-parent", Action::Folder(FolderMove::Parent)),
                    ("menu-list-jump", Action::ShowJump),
                    (slide, Action::ShowSlide),
                    ("menu-list-refresh", Action::RefreshList),
                ] {
                    if matches!(
                        action,
                        Action::Folder(FolderMove::Prev) | Action::ShowJump | Action::RefreshList
                    ) {
                        ui.separator();
                    }
                    let mut r = ui.add(button(key, action));
                    if let Some(note) = action.note() {
                        r = r.on_hover_text(t(note));
                    }
                    if r.clicked() {
                        actions.push(action);
                    }
                }
                self.submenu(ui, Menu::Sort, actions);
            }
            Menu::Sort => {
                let explorer = self.view_order.is_some();
                if cfg!(windows)
                    && ui
                        .radio(explorer, t("menu-sort-explorer"))
                        .on_hover_text(t("menu-sort-explorer-note"))
                        .clicked()
                {
                    actions.push(Action::SortLikeExplorer);
                }
                for (sort, key) in SortKey::ALL {
                    if theme::menu_choice(ui, |ui| ui.radio(s.sort == sort && !explorer, t(key)))
                        .clicked()
                    {
                        actions.push(Action::SetSort(sort));
                    }
                }
                ui.separator();
                let reverse = Action::ToggleSortReverse;
                if check(ui, s.sort_reverse, "menu-sort-reverse", reverse).clicked() {
                    actions.push(reverse);
                }
                let natural = Action::ToggleSortNatural;
                if check(ui, s.sort_natural, "menu-sort-natural", natural)
                    .on_hover_text(t("menu-sort-natural-note"))
                    .clicked()
                {
                    actions.push(natural);
                }
            }
            Menu::Wallpaper => self.wallpaper_items(ui, actions),
            Menu::Other => {
                item(
                    ui,
                    actions,
                    "menu-other-settings",
                    Action::ShowSettings,
                    true,
                );
                // キーの割り当てでは「キー設定」と「マウス設定」に分かれるが、開く画面は同じ。
                // キーは、割り当てのあるほうを添える。
                let keys = Action::ShowInput(InputTab::Keys);
                let shortcut = [keys, Action::ShowInput(InputTab::Mouse)]
                    .map(|a| self.keymap.label(a))
                    .into_iter()
                    .find(|label| !label.is_empty())
                    .unwrap_or_default();
                let input = egui::Button::new(t("menu-other-input")).shortcut_text(shortcut);
                if ui.add(input).clicked() {
                    actions.push(keys);
                }
                item(ui, actions, "menu-other-assoc", Action::ShowAssoc, true);
                ui.separator();
                self.submenu(ui, Menu::Theme, actions);
                self.submenu(ui, Menu::Language, actions);
                ui.separator();
                self.submenu(ui, Menu::Wallpaper, actions);
                ui.separator();
                item(ui, actions, "menu-help", Action::ShowHelp, true);
                item(ui, actions, "menu-input-list", Action::ShowInputList, true);
                ui.separator();
                item(ui, actions, "menu-other-about", Action::ShowAbout, true);
            }
            Menu::Theme => {
                for (setting, key) in ThemeSetting::ALL {
                    if theme::menu_choice(ui, |ui| ui.radio(s.theme == setting, t(key))).clicked() {
                        actions.push(Action::SetTheme(setting));
                    }
                }
            }
            Menu::Language => {
                let auto = LanguageSetting::Auto;
                if theme::menu_choice(ui, |ui| ui.radio(s.language == auto, t("language-auto")))
                    .clicked()
                {
                    actions.push(Action::SetLanguage(auto));
                }
                for lang in Language::ALL {
                    let setting = lang.as_setting();
                    let on = s.language == setting;
                    if theme::menu_choice(ui, |ui| ui.radio(on, lang.native_name())).clicked() {
                        actions.push(Action::SetLanguage(setting));
                    }
                }
            }
        }
    }

    /// ツールバーの並び。
    fn toolbar_items(&self) -> Vec<Item<Action>> {
        use Item::{Button, Separator};
        let manga = &self.settings.manga;
        let (left, right) = if manga.is_reversed() && manga.reverse_toolbar {
            (Action::Next, Action::Prev)
        } else {
            (Action::Prev, Action::Next)
        };
        let mut items = vec![
            Button(Icon::First, Action::First),
            Button(Icon::Prev, left),
            Button(Icon::Next, right),
            Button(Icon::Last, Action::Last),
            Separator,
            Button(Icon::ZoomIn, Action::ZoomIn),
            Button(Icon::ZoomOut, Action::ZoomOut),
            Button(Icon::OriginalSize, Action::OriginalSize),
            Button(Icon::FitToWindow, Action::FitToWindow),
            Button(Icon::ZoomLock, Action::ToggleZoomLock),
            Separator,
            Button(Icon::Slide, Action::ShowSlide),
            Button(Icon::Fullscreen, Action::ToggleFullscreen),
        ];
        if self.image.as_ref().is_some_and(|i| i.is_animated()) {
            items.push(Separator);
            let icon = if self.anim_paused {
                Icon::Play
            } else {
                Icon::Pause
            };
            items.push(Button(icon, Action::ToggleAnimPause));
            items.push(Button(Icon::Next, Action::AnimNextFrame));
        }
        items
    }

    /// ツールバーの幅（ウィンドウを画像に合わせるときに、これより狭くしない）。
    fn toolbar_width(&self, ctx: &egui::Context) -> f32 {
        let spacing = ctx.global_style().spacing.item_spacing.x;
        let margin = ctx.global_style().spacing.window_margin.sum().x;
        toolbar::width(&self.toolbar_items(), self.settings.toolbar_large, spacing) + margin
    }

    fn toolbar(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let t = |k: &str| self.i18n.tr(k);
        let large = self.settings.toolbar_large;
        let items = self.toolbar_items();
        let has_image = self.image.is_some();
        ui.horizontal(|ui| {
            if self.settings.toolbar_center {
                let w = toolbar::width(&items, large, ui.spacing().item_spacing.x);
                ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
            }
            for item in items {
                match item {
                    Item::Separator => toolbar::separator(ui, large),
                    Item::Button(icon, action) => {
                        let (tip, on) = match action {
                            Action::First => ("menu-list-first", false),
                            Action::Prev => ("menu-list-prev", false),
                            Action::Next => ("menu-list-next", false),
                            Action::Last => ("menu-list-last", false),
                            Action::ZoomIn => ("menu-view-zoom-in", false),
                            Action::ZoomOut => ("menu-view-zoom-out", false),
                            Action::OriginalSize => ("menu-view-original-size", false),
                            Action::FitToWindow => ("menu-view-fit-to-window", false),
                            Action::ToggleZoomLock => {
                                ("menu-view-zoom-lock", self.settings.zoom_lock)
                            }
                            Action::ShowSlide if self.slide.is_some() => {
                                ("menu-list-slide-stop", true)
                            }
                            Action::ShowSlide => ("menu-list-slide", false),
                            Action::ToggleFullscreen => ("menu-view-fullscreen", self.fullscreen),
                            Action::ToggleAnimPause => ("menu-anim-pause", self.anim_paused),
                            Action::AnimNextFrame => ("menu-anim-next-frame", false),
                            _ => ("", false),
                        };
                        let enabled = has_image || matches!(action, Action::ToggleFullscreen);
                        let r = toolbar::button(ui, icon, large, on, enabled)
                            .on_hover_text(self.with_key(t(tip), action));
                        if r.clicked() {
                            actions.push(action);
                        }
                    }
                }
            }
        });
    }

    /// 全画面のときと「自動で出し入れ」のとき：カーソルを上・下の端に寄せたら、
    /// ツールバーとステータスバーを画像に重ねて出す。Ctrl か Shift を押している間は出さない。
    fn auto_bars(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let area = self.view_area;
        let (pointer, held) = ctx.input(|i| {
            (
                i.pointer.hover_pos(),
                i.modifiers.ctrl || i.modifiers.shift || i.modifiers.command,
            )
        });
        let Some(p) = pointer.filter(|_| !held && area.is_positive()) else {
            self.auto_bar_rects = [None, None];
            return;
        };
        let zone = AUTO_BAR_ZONE;
        let near_top =
            p.y <= area.top() + zone || self.auto_bar_rects[0].is_some_and(|r| r.contains(p));
        let near_bottom =
            p.y >= area.bottom() - zone || self.auto_bar_rects[1].is_some_and(|r| r.contains(p));
        let frame = egui::Frame::side_top_panel(&ctx.global_style());
        self.auto_bar_rects = [None, None];
        if near_top && self.settings.show_toolbar {
            let r = egui::Area::new(egui::Id::unique("toolbar_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(area.min)
                .show(ctx, |ui| {
                    frame.show(ui, |ui| {
                        ui.set_width(area.width() - frame.total_margin().sum().x);
                        self.toolbar(ui, actions);
                    });
                });
            self.auto_bar_rects[0] = Some(r.response.rect);
        }
        if near_bottom && self.settings.show_status_bar {
            let h = self.settings.status_bar_height;
            let r = egui::Area::new(egui::Id::unique("status_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos2(area.left(), area.bottom() - h))
                .show(ctx, |ui| {
                    frame.show(ui, |ui| {
                        ui.set_width(area.width() - frame.total_margin().sum().x);
                        self.status_bar(ui);
                    });
                });
            self.auto_bar_rects[1] = Some(r.response.rect);
        }
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(img) = &self.image {
                ui.label(self.shown_name(&img.path, false));
                ui.separator();
                let (w, h) = img.original_size();
                if img.bits_per_pixel > 0 {
                    ui.label(format!("{w} × {h} × {}bpp", img.bits_per_pixel));
                } else {
                    ui.label(format!("{w} × {h}"));
                }
                ui.separator();
                if img.is_animated() {
                    let count = img
                        .frame_count()
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "…".to_owned());
                    let frame = steady::number(self.anim_frame + 1, &count);
                    let args = [("frame", frame.as_str()), ("count", &count)];
                    let text = self.i18n.tr_args("status-frame", &args);
                    steady::label(ui, &text).on_hover_text(self.anim_stats_text());
                    if self.anim_paused {
                        ui.label(self.i18n.tr("status-anim-paused"));
                    }
                    ui.separator();
                }
                if let Some(i) = self.list.index {
                    let count = self.list.len();
                    let widest = match self.shown_partner() {
                        Some(_) => format!("{count}-{count}"),
                        None => count.to_string(),
                    };
                    let number = steady::number(self.shown_number(i), widest);
                    steady::label(ui, &format!("{number} / {count}"));
                    if self.list.is_current_gone() {
                        theme::warn_label(ui, self.i18n.tr("status-gone"));
                    }
                    ui.separator();
                }
                if let Some(scale) = self.current_scale() {
                    let percent = format!("{:.1}", scale * 100.0)
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_owned();
                    let percent = steady::number(percent, "100.0");
                    let text = self.i18n.tr_args("status-zoom", &[("percent", &percent)]);
                    steady::label(ui, &text);
                    ui.separator();
                }
                if self.selecting.selection.on {
                    self.select_status(ui);
                    return;
                }
                // ディスク上とメモリ上（表示用の RGBA）の大きさ、更新日時（シート No.184）。
                let memory = img.width as u64 * img.height as u64 * 4;
                ui.label(self.i18n.tr_args(
                    "status-sizes",
                    &[
                        ("format", &img.format),
                        ("disk", &human_size(img.file_size)),
                        ("memory", &human_size(memory)),
                    ],
                ));
                if let Some(t) = img.modified {
                    ui.separator();
                    if let Some(text) = local_time(t) {
                        ui.label(text);
                    }
                }
                ui.separator();
                ui.label(format!("{} ms", img.load_time.as_millis()));
                if img.truncated {
                    ui.separator();
                    theme::warn_label(ui, self.i18n.tr("warn-truncated"));
                }
            }
            if self.pending_path.is_some() {
                ui.separator();
                ui.label(self.i18n.tr("loading"));
            }
            let committing = self.adjusting.is_committing();
            let busy = committing.then_some("status-editing");
            if let Some(key) = self.editing.busy_key().or(busy) {
                ui.separator();
                ui.label(self.i18n.tr(key));
            }
            if self.folder_search.is_some() {
                ui.separator();
                let text = match self.keymap.label(Action::Exit) {
                    "" => self.i18n.tr("folder-searching"),
                    key => self.i18n.tr_args("folder-searching-key", &[("key", key)]),
                };
                ui.label(text);
            }
            for w in &self.warnings {
                ui.separator();
                theme::warn_label(ui, w);
            }
        });
    }

    /// 画像の上でのマウスの操作。
    fn mouse_input(&mut self, ui: &egui::Ui, response: &egui::Response, actions: &mut Vec<Action>) {
        use egui::{Event, MouseWheelUnit, PointerButton::Primary, PointerButton::Secondary};
        let area = self.image_area;
        let ctx = ui.ctx();
        let on_image = response.hovered() || response.is_pointer_button_down_on();
        let menu_open = self.menu_was_open;
        let (events, now) = ctx.input(|i| (i.events.clone(), i.time));
        let mut outputs = Vec::new();
        let mut hovered = Vec2::ZERO;
        let gestures = self.settings.input.gestures;
        for mut e in events {
            // 2枚並べているとき、左の画像の上の操作は、右の画像の同じ所として扱う。
            if let Event::PointerButton { pos, .. } | Event::PointerMoved(pos) = &mut e {
                if !self.mouse.is_pressed() && !self.selecting.selection.is_dragging() {
                    let shift = self.pane_shift(*pos);
                    if shift != self.pointer_shift {
                        self.pointer_shift = shift;
                        self.hover_at = None;
                    }
                }
                *pos += self.pointer_shift;
            }
            match e {
                Event::Touch { id, phase, pos, .. } if gestures => {
                    if phase == egui::TouchPhase::Start
                        && (menu_open || !self.view_area.contains(pos) || self.is_on_divider(pos))
                    {
                        continue;
                    }
                    let room = self.room();
                    if let Some(swipe) = self.touch.event(id, phase, pos, now, room) {
                        if self.selecting.selection.on {
                            continue; // 指での選択を、ファイルの移動にしない。
                        }
                        // 続けて届く「左ボタンを離した」を、クリックにしない。
                        self.mouse.cancel();
                        actions.push(match swipe {
                            Swipe::Left => Action::RightFile,
                            Swipe::Right => Action::LeftFile,
                        });
                    }
                    if self.touch.is_multi() {
                        self.mouse.cancel();
                        self.selecting.selection.release();
                    }
                }
                Event::WindowFocused(true) => self.focused_at = now,
                Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers,
                } if on_image => {
                    // タイトルバーが無いときは、Ctrl を押しながらの左ドラッグでウィンドウを動かす。
                    let no_caption = !self.settings.show_caption && !self.fullscreen;
                    if button == Primary && modifiers.ctrl && no_caption {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                        continue;
                    }
                    let activating = self.settings.input.ignore_activating_click
                        && now - self.focused_at < ACTIVATING_CLICK_SECONDS;
                    // メニューの外を押したら、すぐにメニューを閉じる（egui は、離すまで閉じず、
                    // ドラッグでは閉じない）。そのままドラッグできるが、クリックの機能は行わない。
                    let closing = menu_open && button != Secondary;
                    if menu_open {
                        egui::Popup::close_all(ctx);
                    }
                    if self.selecting.selection.on && button == Primary {
                        if !activating {
                            self.select_press(ctx, pos, closing);
                        }
                        continue;
                    }
                    self.mouse.press(button, pos, activating || closing);
                }
                Event::PointerButton {
                    pos,
                    button,
                    pressed: false,
                    ..
                } => outputs.extend(self.mouse.release(button, pos, now, &self.mouse_map)),
                Event::PointerMoved(pos) => {
                    if let Some(last) = self.hover_at.replace(pos) {
                        hovered += pos - last;
                    }
                    let slack = self.settings.input.drag_slack;
                    outputs.extend(self.mouse.moved(pos, slack, &self.mouse_map));
                }
                Event::PointerGone => self.hover_at = None,
                // Ctrl（macOSではCmd）付きのホイールは、下の zoom_delta に入る。
                Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } if on_image && !modifiers.command && !modifiers.ctrl => {
                    // マウスのホイールは1段ごと、タッチパッドの細かいスクロールはためてから送る。
                    self.wheel_accum += match unit {
                        MouseWheelUnit::Point => delta.y,
                        _ => delta.y * WHEEL_STEP,
                    };
                }
                _ => {}
            }
        }
        if self
            .mouse
            .keep_down(|b| ctx.input(|i| i.pointer.button_down(b)))
        {
            outputs.push(mouse::Output::DragEnd);
        }
        let step = WHEEL_STEP * 100.0 / self.settings.input.wheel_sensitivity.max(1) as f32;
        if self.wheel_accum.abs() >= step {
            outputs.extend(self.mouse.wheel(self.wheel_accum > 0.0, &self.mouse_map));
            self.wheel_accum = 0.0;
        }

        for output in outputs {
            match output {
                mouse::Output::Action(a) => actions.push(a),
                mouse::Output::Drag(Drag::Scroll, delta, _) => {
                    self.view.pan += delta * self.settings.input.drag_scroll as f32 / 100.0;
                }
                mouse::Output::Drag(Drag::Zoom, delta, from) => {
                    let input = &self.settings.input;
                    let amount = input.drag_zoom_direction.amount(delta);
                    let speed = input.drag_zoom as f32 / 100.0;
                    self.fast_zoom = input.drag_zoom_fast;
                    self.zoom_by((amount * speed * DRAG_ZOOM_RATE).exp(), from);
                }
                mouse::Output::Drag(Drag::MoveWindow, ..) => {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                mouse::Output::DragEnd => {
                    self.want_window_fit |= self.fast_zoom;
                    self.fast_zoom = false;
                }
            }
        }

        if let Some(at) = self.touch.long_press(now) {
            self.mouse.cancel();
            self.open_popup(ctx, Menu::Root, at);
        } else if let Some(wait) = self.touch.long_press_in(now) {
            ctx.request_repaint_after(Duration::from_secs_f64(wait));
        }

        self.select_input(ui, response);

        // ホバースクロール：ボタンを押さずにカーソルを動かしたとき。
        if self.settings.hover_scroll
            && !self.selecting.selection.on
            && hovered != Vec2::ZERO
            && response.hovered()
            && !menu_open
            && !self.mouse.is_pressed()
            && !self.touch.is_active()
            && let (Some(at), Some(size), Some(scale)) =
                (self.hover_at, self.image_size(), self.current_scale())
        {
            let input = &self.settings.input;
            let margin = input.hover_margin.min(50) as f32 / 100.0;
            let size = size * scale;
            self.view.pan = view::hover_pan(
                self.view.pan,
                at,
                hovered,
                size,
                area,
                margin,
                input.hover_min,
            );
        }

        // 2本指での移動。
        let two_fingers = ctx
            .multi_touch()
            .filter(|_| gestures && self.touch.is_multi());
        if let Some(m) = two_fingers {
            self.view.pan += m.translation_delta;
        }
        // Ctrl+ホイール（とタッチパッドのピンチ、2本指）で拡大縮小。
        let (zoom, pointer) = ctx.input(|i| (i.zoom_delta(), i.pointer.hover_pos()));
        let pointer = two_fingers.map(|m| m.center_pos).or(pointer);
        let pointer = pointer.map(|p| p + self.pane_shift(p));
        let is_touch = ctx.multi_touch().is_some();
        if (on_image && !is_touch || two_fingers.is_some()) && zoom != 1.0 {
            self.zoom_by(zoom, pointer.unwrap_or(area.center()));
            self.want_window_fit = true;
        }
    }

    /// 画像が、表示領域の左右にはみ出しているか。
    fn room(&self) -> Room {
        let (Some(size), Some(scale)) = (self.image_size(), self.current_scale()) else {
            return Room::default();
        };
        let over = (size.x * scale - self.image_area.width()) / 2.0;
        Room {
            left: over - self.view.pan.x > 1.0,
            right: over + self.view.pan.x > 1.0,
        }
    }

    fn open_popup(&mut self, ctx: &egui::Context, menu: Menu, at: egui::Pos2) {
        self.popup_menu = Some((menu, at));
        egui::Popup::open_id(ctx, popup_id());
    }

    /// `at` の位置を動かさずに、倍率を `factor` 倍にする。
    fn zoom_by(&mut self, factor: f32, at: egui::Pos2) {
        if let (Some(size), Some(scale)) = (self.image_size(), self.current_scale()) {
            let area = self.image_area;
            let fit = self.fit();
            self.view
                .zoom_to(scale * factor, at - area.center(), size, area, &fit);
        }
    }

    fn image_view(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let whole = ui.max_rect();
        self.view_area = whole;
        let compare = self.adjusting.compare();
        let (area, pane) = match (compare, self.image.is_some()) {
            (Compare::Side, true) => {
                let (area, pane) = compare::right_pane(whole, ui.ctx().pixels_per_point());
                (area, Some(pane))
            }
            _ => (whole, None),
        };
        self.image_area = area;
        self.pane = pane;
        let response = ui.allocate_rect(whole, Sense::click_and_drag());
        let painter = ui.painter_at(whole);
        painter.rect_filled(whole, 0.0, theme::palette().canvas);

        self.mouse_input(ui, &response, actions);

        let Some(size) = self.image_size() else {
            let loading = self.pending_path.is_some()
                || self.initial_path.is_some()
                || self.opening.is_some();
            if self.error.is_none() && loading {
                return; // 最初の画像を読んでいる間は、案内の文字を出さない。
            }
            let color = theme::palette().canvas_text;
            // ファイルを重ねている間は、真ん中に別の案内が出る。
            let covered = self.drop_state(ui.ctx()) != drop_zone::State::Idle;
            match self.error.clone() {
                _ if covered => {}
                Some(error) => {
                    // 長いパスが入ることがあるので、幅に収まるように折り返す。
                    let font = egui::FontId::proportional(16.0);
                    let width = (area.width() - 32.0).max(100.0);
                    let mut job = egui::text::LayoutJob::simple(error, font, color, width);
                    job.halign = egui::Align::Center;
                    let galley = painter.layout_job(job);
                    let top = area.center().y - galley.size().y / 2.0;
                    painter.galley(pos2(area.center().x, top), galley, color);
                }
                None => {
                    let hint = self.i18n.tr("empty-hint");
                    drop_zone::empty_view(&painter, area, hint, color);
                }
            }
            self.draw_toast(ui, &painter, area);
            return;
        };
        let fit = self.fit();

        let rect = self.view.image_rect(size, area, &fit);
        let rect = snap_rect(rect, ui.ctx().pixels_per_point());

        self.draw_compared(ui, rect);
        self.compare_marks(ui, rect);

        // スクロールバー（全画面のときは出さない）。動かした分だけ画像を逆へずらす。
        if self.settings.show_scroll_bars && !self.fullscreen {
            let moved = scrollbar::show(ui, area, rect);
            if moved != Vec2::ZERO {
                self.view.pan -= moved;
            }
        }

        self.draw_filename(&painter, whole);
        self.draw_toast(ui, &painter, whole);
    }

    fn draw_checker(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) {
        // 透明部分の背景：市松模様か、一色（シート No.22・No.34）。
        let st = &self.settings;
        let colors = (st.checker_color1, st.checker_color2);
        if colors != self.checker_colors {
            self.checker = make_checker(ctx, colors.0, colors.1);
            self.checker_colors = colors;
        }
        if self.settings.checker_tile {
            let cell = self.settings.checker_size.clamp(1.0, 256.0);
            let cells = rect.size() / (cell * 2.0);
            painter.image(
                self.checker.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(cells.x, cells.y)),
                Color32::WHITE,
            );
        } else {
            let [r, g, b] = self.settings.checker_color1;
            painter.rect_filled(rect, 0.0, Color32::from_rgb(r, g, b));
        }
    }

    /// 画像の上の一時的な知らせ。入力は受けないので操作の邪魔をしない。
    fn draw_toast(&mut self, ui: &egui::Ui, painter: &egui::Painter, area: Rect) {
        let Some((text, until)) = &self.toast else {
            return;
        };
        let now = ui.input(|i| i.time);
        if now >= *until {
            self.toast = None;
            return;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(until - now));
        let galley =
            painter.layout_no_wrap(text.clone(), egui::FontId::proportional(14.0), TOAST_COLOR);
        let pad = vec2(12.0, 6.0);
        let size = galley.size() + pad * 2.0;
        let bg = Rect::from_center_size(
            pos2(area.center().x, area.top() + 12.0 + size.y / 2.0),
            size,
        );
        painter.rect_filled(bg, 6.0, Color32::from_black_alpha(200));
        painter.galley(bg.min + pad, galley, TOAST_COLOR);
    }

    /// キャプション：ファイル名（またはフルパス）と状態タグ（シート No.148・No.183）。
    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match self.list.current() {
            Some(p) => {
                let full = self.settings.caption_full_path;
                let mut name = self.shown_name(p, full);
                if self.list.is_archive() && !full {
                    let archive = self.list.dir.file_name().unwrap_or_default();
                    let sep = std::path::MAIN_SEPARATOR;
                    name = format!("{}{sep}{name}", archive.to_string_lossy());
                }
                let tags: String = self.state_tags().iter().map(|k| self.i18n.tr(k)).collect();
                format!("{name}{tags} - {}", app_info::APP_NAME)
            }
            // フォルダー名は出さない（アプリの名前のように見えるため）。画面の中の知らせに出る。
            None => app_info::APP_NAME.to_owned(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// 状態タグ（翻訳のキー）：〈Zoom〉〈Fit〉〈見開き〉〈自動〉〈アニメ〉〈透明〉〈書庫〉。
    fn state_tags(&self) -> Vec<&'static str> {
        let mut tags = Vec::new();
        let Some(img) = &self.image else { return tags };
        if self.view.manual_zoom.is_some() {
            tags.push("tag-zoom");
        } else if self.current_scale().is_some_and(|s| (s - 1.0).abs() > 1e-4) {
            tags.push("tag-fit");
        }
        if self.shown_partner().is_some() {
            tags.push("tag-spread");
        }
        if self.editing.is_changed() {
            tags.push("tag-changed");
        }
        if self.slide.is_some() {
            tags.push("tag-slide");
        }
        if img.is_animated() {
            tags.push("tag-anim");
        }
        if img.has_alpha {
            tags.push("tag-alpha");
        }
        if self.list.is_archive() {
            tags.push("tag-archive");
        }
        tags
    }

    /// 全画面（またはキャプションを隠したとき）に、画像の上へファイル名を出す（シート No.147）。
    fn draw_filename(&self, painter: &egui::Painter, area: Rect) {
        let s = &self.settings;
        let show = if self.fullscreen {
            s.filename_in_fullscreen
        } else {
            !s.show_caption && s.filename_without_caption
        };
        let Some(p) = self.list.current().filter(|_| show) else {
            return;
        };
        let name = self.shown_name(p, false);
        let text = match self.list.index {
            Some(i) => format!("{name}  ({}/{})", self.shown_number(i), self.list.len()),
            None => name,
        };
        let [r, g, b] = s.filename_color;
        let color = Color32::from_rgb(r, g, b);
        let size = s.filename_size.clamp(6.0, 96.0);
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(size), color);
        let pad = vec2(8.0, 4.0);
        let margin = 8.0;
        let box_size = galley.size() + pad * 2.0;
        let x = match s.filename_corner {
            Corner::TopLeft | Corner::BottomLeft => area.left() + margin,
            Corner::TopRight | Corner::BottomRight => area.right() - margin - box_size.x,
        };
        let y = match s.filename_corner {
            Corner::TopLeft | Corner::TopRight => area.top() + margin,
            Corner::BottomLeft | Corner::BottomRight => area.bottom() - margin - box_size.y,
        };
        let bg = Rect::from_min_size(pos2(x, y), box_size);
        if s.filename_background {
            let [r, g, b, a] = s.filename_bg_color;
            painter.rect_filled(bg, 4.0, Color32::from_rgba_unmultiplied(r, g, b, a));
        }
        painter.galley(bg.min + pad, galley, color);
    }

    /// 全画面で、しばらく動かさないマウスカーソルを隠す（ボタンを押している間は出す。シート No.144）。
    fn hide_idle_cursor(&self, ctx: &egui::Context) {
        if !(self.fullscreen && self.settings.hide_cursor_in_fullscreen) {
            return;
        }
        let (idle, down) =
            ctx.input(|i| (i.pointer.time_since_last_movement(), i.pointer.any_down()));
        if down {
            return;
        }
        if idle >= CURSOR_HIDE_SECONDS {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f32(
                CURSOR_HIDE_SECONDS - idle,
            ));
        }
    }

    /// 全画面にする・戻す。OS 側が切り替え終わるまで少し待ってから、また位置を覚える。
    fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        self.fullscreen = on;
        // 切り替えてすぐ閉じても覚えているように、落ち着くのを待たずに書いておく。
        self.settings.window_fullscreen = on;
        self.fullscreen_settle_until = ctx.input(|i| i.time) + FULLSCREEN_SETTLE_SECONDS;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
    }

    /// 全画面で始めるときの覆いを、本番の画面が全画面で何回か描かれたら外す。
    /// まだ全画面の大きさになっていなければ true。
    fn wait_for_fullscreen(&mut self, ctx: &egui::Context) -> bool {
        let Some(frames) = &mut self.covered_frames else {
            return false;
        };
        let (inner, monitor, time) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.monitor_size, i.time)
        });
        let filled = inner
            .zip(monitor)
            .is_some_and(|(r, m)| (r.size() - m).abs().max_elem() < 1.0);
        if filled {
            *frames += 1;
        }
        // 描いたものが画面に出るまでに少しかかるので、余裕を見る。全画面にならなければ諦める。
        let done =
            *frames > COVERED_FRAMES || !self.fullscreen || time > self.fullscreen_settle_until;
        if done {
            self.covered_frames = None;
            #[cfg(windows)]
            crate::first_paint::remove_cover();
        } else {
            ctx.request_repaint();
        }
        !done && !filled
    }

    /// 設定やウィンドウの状態が変わったら、落ち着いてから保存する。
    /// 閉じるときにだけ保存すると、すぐに開き直したときに間に合わないことがある。
    fn save_when_settled(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.settings != self.last_settings {
            self.last_settings = self.settings.clone();
            self.save_at = Some(now + SAVE_DELAY_SECONDS);
        }
        let Some(at) = self.save_at else { return };
        if now >= at {
            self.save_at = None;
            self.sync_allow_multiple();
            if let Some(saver) = &mut self.saver {
                saver.save_in_background(self.settings.clone());
                self.saved_allow_multiple = self.settings.allow_multiple;
            }
        } else {
            ctx.request_repaint_after(Duration::from_secs_f64(at - now));
        }
    }

    /// ウィンドウの位置・大きさ・状態を覚えておく（`save_when_settled` と、閉じるときに保存する）。
    fn track_window(&mut self, ctx: &egui::Context) {
        let (inner, outer, maximized) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.maximized)
        });
        let maximized = maximized.unwrap_or(false);
        let s = &mut self.settings;
        // 全画面・最大化のときは、戻したときの状態、位置、大きさを残しておく。
        s.window_fullscreen = self.fullscreen;
        if self.fullscreen {
            return;
        }
        s.window_maximized = maximized;
        if maximized {
            return;
        }
        if let Some(r) = inner {
            s.window_width = r.width();
            s.window_height = r.height();
        }
        if let Some(o) = outer {
            s.window_x = Some(o.min.x);
            s.window_y = Some(o.min.y);
            s.window_outer_width = o.width();
            s.window_outer_height = o.height();
            s.window_scale = ctx.pixels_per_point();
        }
    }

    /// ズームのダイアログ：倍率を % で入れる。
    fn zoom_window(&mut self, ctx: &egui::Context) {
        let Some(mut percent) = self.zoom_dialog else {
            return;
        };
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new(self.i18n.tr("zoom-dialog-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .auto_sized()
            .frame(dialog_frame(ctx))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(
                ctx,
                dialog_body(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(self.i18n.tr("zoom-dialog-label"));
                        let r = steady(
                            ui,
                            &format!("{:.0}.00 %", view::MAX_ZOOM * 100.0),
                            egui::DragValue::new(&mut percent)
                                .range(view::MIN_ZOOM * 100.0..=view::MAX_ZOOM * 100.0)
                                .speed(1.0)
                                .suffix(" %"),
                        );
                        if std::mem::take(&mut self.zoom_dialog_opened) {
                            focus_number(ctx, &r);
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            apply = true;
                        }
                    });
                    ui.add_space(DIALOG_SPACING);
                    dialog::footer(ui, |ui| {
                        let t = |k: &str| self.i18n.tr(k);
                        apply |= dialog::button(ui, true, &t("button-ok"), "Enter").clicked();
                        cancel = dialog::button(ui, true, &t("button-cancel"), "Esc").clicked();
                    });
                }),
            );
        self.zoom_dialog = Some(percent);
        if apply {
            if let Some(size) = self.image_size() {
                let fit = self.fit();
                self.view
                    .zoom_to(percent / 100.0, Vec2::ZERO, size, self.image_area, &fit);
                self.want_window_fit = true;
            }
            self.zoom_dialog = None;
        } else if cancel || !open {
            self.zoom_dialog = None;
        }
    }

    /// 関連付けのダイアログ：チェックを付けた形式をすぐ OS に登録し、外した形式の登録をすぐ消す。
    fn assoc_window(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.assoc_dialog.take() else {
            return;
        };
        let t = |k: &str| self.i18n.tr(k);
        let args = [("app", app_info::APP_NAME)];

        // 登録したい形式。`assoc::EXTENSIONS` と同じ順。
        let mut wanted = dialog.status.registered.clone();
        let mut fix_exe = false;
        let open = dialog::show(
            ctx,
            &self.i18n,
            t("assoc-title"),
            Some(Topic::Assoc),
            |ui| {
                ui.set_max_width(ASSOC_DIALOG_WIDTH);
                ui.label(self.i18n.tr_args("assoc-step1", &args));
                ui.add_space(DIALOG_SPACING);
                let mut clicked = None;
                for (name, title, range) in [
                    ("images", "assoc-images", 0..IMAGE_EXTENSIONS.len()),
                    (
                        "archives",
                        "assoc-archives",
                        IMAGE_EXTENSIONS.len()..assoc::EXTENSIONS.len(),
                    ),
                ] {
                    ui.horizontal(|ui| {
                        ui.strong(t(title));
                        for (key, on) in [("assoc-all", true), ("assoc-none", false)] {
                            if ui.small_button(t(key)).clicked() {
                                wanted[range.clone()].fill(on);
                            }
                        }
                    });
                    indented(ui, |ui| {
                        egui::Grid::new(name).show(ui, |ui| {
                            for (n, i) in range.enumerate() {
                                let text = format!(".{}", assoc::EXTENSIONS[i]);
                                if ui.checkbox(&mut wanted[i], text).changed() {
                                    clicked = Some(i);
                                }
                                if n % 5 == 4 {
                                    ui.end_row();
                                }
                            }
                        });
                    });
                    ui.add_space(DIALOG_SPACING);
                }
                if let Some(i) = clicked {
                    let extensions = &assoc::EXTENSIONS;
                    for (j, ext) in extensions.iter().enumerate() {
                        if assoc::go_together(extensions[i], ext) {
                            wanted[j] = wanted[i];
                        }
                    }
                }
                if dialog.status.other_exe {
                    theme::warn_label(ui, t("assoc-other-exe"));
                    fix_exe = ui.button(t("assoc-fix-exe")).clicked();
                }
                match &dialog.message {
                    Some(Ok(text)) => {
                        ui.label(text);
                    }
                    Some(Err(text)) => {
                        theme::warn_label(ui, text);
                    }
                    None => {}
                }
                ui.separator();
                let (step2, button) = match cfg!(windows) {
                    true => ("assoc-step2", "assoc-open-settings"),
                    false => ("assoc-step2-linux", "assoc-set-default"),
                };
                ui.label(self.i18n.tr_args(step2, &args));
                ui.add_space(DIALOG_SPACING);
                let button = egui::Button::new(t(button));
                if ui.add_enabled(dialog.status.any(), button).clicked() {
                    match assoc::set_default() {
                        // Windows では設定の画面が開くだけ。
                        Ok(()) if cfg!(windows) => {}
                        Ok(()) => dialog.message = Some(Ok(t("assoc-default-set"))),
                        Err(e) => {
                            let text = self.i18n.tr_args("assoc-error", &[("reason", &e)]);
                            dialog.message = Some(Err(text));
                        }
                    }
                }
            },
        );
        if fix_exe || wanted != dialog.status.registered {
            let extensions: Vec<&str> = assoc::EXTENSIONS
                .iter()
                .zip(&wanted)
                .filter_map(|(ext, on)| on.then_some(*ext))
                .collect();
            dialog.message = assoc::register(&extensions)
                .err()
                .map(|e| Err(self.i18n.tr_args("assoc-error", &[("reason", &e)])));
            // うまくいかなかったときも、チェックは実際の登録のとおりに戻る。
            dialog.status = assoc::status();
        }
        self.assoc_dialog = open.then_some(dialog);
    }

    /// 設定の画面。「OK」か「適用」で、直した値を使い始める。
    fn settings_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.settings_dialog else {
            return;
        };
        let outcome = dialog.show(ctx, &self.i18n, &self.settings);
        let import = outcome.apply && dialog.imported().is_some();
        let new_font = outcome.apply && !import && dialog.apply_to(&mut self.settings);
        let transfer = dialog.take_transfer_request();
        if let Some(target) = dialog.take_input_target() {
            let input = &self.settings.input;
            let new = || InputDialog::new(input, InputTab::Keys);
            self.input_dialog.get_or_insert_with(new).go(target);
            ctx.request_repaint();
        }
        // 読み込んだ設定を反映できなかったときは、理由を見せるために閉じない。
        let failed = import && !self.apply_import(ctx);
        if outcome.close && !failed {
            self.settings_dialog = None;
        }
        if new_font {
            self.reload_fonts(ctx);
        }
        if let Some(request) = transfer {
            self.transfer_settings(ctx, request);
        }
    }

    fn input_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.input_dialog else {
            return;
        };
        let (outcome, input) = dialog.show(ctx, &self.i18n, &self.settings.input);
        if outcome.apply {
            self.settings.input = input.clone();
            self.keymap = Keymap::new(&input.keys);
            self.mouse_map = MouseMap::new(&input.mouse);
        }
        if outcome.close {
            self.input_dialog = None;
        }
    }

    /// 「キーとマウスの一覧」。
    fn list_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.list_dialog else {
            return;
        };
        let change = match dialog.show(ctx, &self.settings.input, &self.i18n) {
            ListOutcome::Open => return,
            ListOutcome::Close => None,
            ListOutcome::ChangeKeys => Some(InputTab::Keys),
            ListOutcome::ChangeMouse => Some(InputTab::Mouse),
        };
        self.list_dialog = None;
        if let Some(tab) = change {
            self.apply(ctx, Action::ShowInput(tab));
        }
    }

    /// ヘルプを開く。`topic` があれば、その箇所を出す。
    fn open_help(&mut self, ctx: &egui::Context, topic: Option<Topic>) {
        let dir = self.settings_path.as_deref().and_then(Path::parent);
        let language = Language::resolve(self.settings.language, self.os_locale.as_deref());
        let error = self.help_error.clone();
        let repaint = ctx.clone();
        let result = help::write_page(language, dir, topic).map(|path| {
            os_open::open_file(&path, move |e| {
                *error.lock().unwrap() = Some(e);
                repaint.request_repaint();
            });
        });
        if let Err(e) = result {
            *self.help_error.lock().unwrap() = Some(e);
        }
    }

    /// ヘルプを開けなかったと分かったら、知らせる。
    fn follow_help(&mut self, ctx: &egui::Context) {
        let error = self.help_error.lock().unwrap().take();
        if let Some(e) = error {
            let text = self.i18n.tr_args("help-error", &[("reason", &e)]);
            self.show_toast(ctx, text);
        }
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let t = |key: &str| self.i18n.tr(key);
        let about = [
            ("app", app_info::APP_NAME),
            ("version", app_info::APP_VERSION),
        ];
        let settings_dir = self.settings_path.as_deref().and_then(Path::parent);
        let mut url = None;
        let mut open_folder = false;
        let open = dialog::show(ctx, &self.i18n, t("menu-other-about"), None, |ui| {
            ui.set_max_width(ABOUT_DIALOG_WIDTH);
            ui.label(self.i18n.tr_args("about-text", &about));
            ui.add_space(DIALOG_SPACING);
            let mut link = |ui: &mut egui::Ui, text: String, target: &'static str| {
                if ui.link(text).on_hover_text(target).clicked() {
                    url = Some(target);
                }
            };
            ui.scope(|ui| {
                // ライセンスの行だけが高くならないよう、行の高さを文字に合わせ、間隔でそろえる。
                ui.spacing_mut().interact_size.y = 0.0;
                ui.spacing_mut().item_spacing.y = DIALOG_SPACING;
                ui.horizontal(|ui| {
                    ui.label(t("about-license"));
                    let name = app_info::LICENSE_NAME.to_owned();
                    link(ui, name, app_info::LICENSE_URL);
                });
                for (key, target) in [
                    ("about-third-party", app_info::THIRD_PARTY_LICENSES_URL),
                    ("about-help", app_info::HELP_URL),
                    ("about-repository", app_info::REPOSITORY_URL),
                ] {
                    link(ui, t(key), target);
                }
            });
            // 場所そのものは出さない（画面の画像を人に見せたとき、ユーザー名などが見えるため）。
            if settings_dir.is_some() {
                ui.add_space(DIALOG_SPACING);
                open_folder = ui.button(t("about-open-settings-folder")).clicked();
            }
            if let Some((key, reason)) = &*self.about_error.lock().unwrap() {
                theme::warn_label(ui, self.i18n.tr_args(key, &[("reason", reason)]));
            }
        });
        self.about_open = open;

        if url.is_none() && !open_folder {
            return;
        }
        *self.about_error.lock().unwrap() = None;
        let on_error = |key: &'static str| {
            let (error, ctx) = (self.about_error.clone(), ctx.clone());
            move |e: String| {
                *error.lock().unwrap() = Some((key, e));
                ctx.request_repaint();
            }
        };
        if let Some(url) = url {
            os_open::open_url(url, on_error("about-open-link-error"));
        }
        if let Some(dir) = settings_dir.filter(|_| open_folder) {
            os_open::open_folder(dir, on_error("about-open-folder-error"));
        }
    }
}

impl eframe::App for SabiApp {
    /// 最小化しているときは ui が呼ばれないので、その間にも要ることはここで行う。
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.follow_allow_multiple(ctx);
        self.poll_inbox(ctx, frame);
        self.owner = files::owner_window(frame);
        self.theme.follow(ctx);
        #[cfg(windows)]
        self.theme.paint_title_bar(self.owner);
        self.follow_file_ops(ctx);
        self.follow_output(ctx);
        self.follow_edit(ctx);
        self.follow_help(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_loader(&ctx);
        self.poll_scaler();
        self.poll_folder_search(&ctx);
        self.poll_opening(&ctx);
        self.advance_animation(&ctx);

        // ファイルのドロップで開く。
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .find(|p| !p.as_os_str().is_empty())
        });
        if let Some(path) = dropped.filter(|p| !self.drop_on_dialog(p)) {
            if self.settings.activate_on_drop {
                raise::to_front(&ctx, frame);
            }
            self.open_path(&ctx, &path);
        }

        if std::mem::take(&mut self.fullscreen_on_start) {
            self.set_fullscreen(&ctx, true);
        }
        // 全画面の状態はOS側の操作でも変わるので合わせる。切り替えの途中は読まない。
        let settling = ctx.input(|i| i.time) < self.fullscreen_settle_until;
        if !settling {
            if let Some(fs) = ctx.input(|i| i.viewport().fullscreen) {
                self.fullscreen = fs;
            }
            self.track_window(&ctx);
        }

        self.menu_was_open = egui::Popup::is_any_open(&ctx);

        // 前後のファイルへの移動は、描く前に行う（前の画像をもう1回描いてから替わるのを防ぐ）。
        let (moves, mut actions): (Vec<_>, Vec<_>) =
            self.keyboard_actions(&ctx).into_iter().partition(|a| {
                use Action::*;
                matches!(
                    a,
                    Next | Prev | LeftFile | RightFile | OneBack | OneForward | SkipNext | SkipPrev
                )
            });
        for a in moves {
            self.apply(&ctx, a);
        }
        let show_bars = !self.fullscreen;

        // 起動時のファイルをもう読み終えていれば、最初の描画から画像を出す。
        // 仮の表示を先に止める（仮の表示が出ていれば、必ずもう読み終えている）。
        // 全画面で始めるときは、本当に全画面になるまで仮の表示（覆い）を続ける。
        let covered = self.wait_for_fullscreen(&ctx);
        let sharp = if covered {
            None
        } else {
            self.first_paint.take().and_then(FirstPaint::finish)
        };
        let first_draw = !self.image_area.is_positive();
        if self.loader.is_preloaded()
            && let Some(p) = self.initial_path.take()
        {
            self.open_initial(&ctx, &p);
        }
        if let Some(sharp) = sharp
            && self
                .image
                .as_ref()
                .is_some_and(|i| i.path == sharp.key.path)
        {
            // 仮の表示のために作った高画質の縮小を引き継ぐ。
            self.scaled = Some(scaler::upload(&ctx, &sharp.image, sharp.key));
        }

        // 全画面のときと「自動で出し入れ」のときは、ツールバーとステータスバーを画像に重ねて、
        // カーソルを端に寄せたときだけ出す。
        let auto_bars = self.fullscreen || self.settings.auto_bars;
        if show_bars && self.settings.show_menu_bar {
            let bar = egui::Panel::top("menu_bar").show(ui, |ui| self.menu_bar(ui, &mut actions));
            self.settings.menu_bar_height = bar.response.rect.height();
        }
        if !auto_bars && self.settings.show_toolbar {
            let bar = egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui, &mut actions));
            self.settings.toolbar_height = bar.response.rect.height();
        }
        if !auto_bars && self.settings.show_status_bar {
            let bar = egui::Panel::bottom("status_bar").show(ui, |ui| self.status_bar(ui));
            self.settings.status_bar_height = bar.response.rect.height();
        }
        if self.is_strip_shown() {
            egui::Panel::bottom("thumbnails")
                .resizable(false)
                .frame(egui::Frame::NONE.fill(theme::palette().canvas))
                .exact_size(self.settings.strip_height())
                .show(ui, |ui| self.thumb_strip(ui, &mut actions));
        }
        self.info_panel(ui);
        self.show_popup_menu(&ctx, &mut actions);
        let grid = self.thumbs.is_grid_open();
        let view = egui::CentralPanel::no_frame().show(ui, |ui| match grid {
            true => self.thumb_grid(ui, &mut actions),
            false => self.image_view(ui, &mut actions),
        });
        let view_area = view.response.rect;
        self.show_drop_overlay(ui, view_area);
        self.rest_unused_thumbs();
        if auto_bars {
            self.auto_bars(&ctx, &mut actions);
        } else {
            self.auto_bar_rects = [None, None];
        }
        if first_draw && self.image.is_some() {
            self.prefetch_neighbors(&ctx);
        }
        // まだ読み終えていなければ、ここで頼む。
        if let Some(p) = self.initial_path.take() {
            self.open_initial(&ctx, &p);
        }
        self.about_window(&ctx);
        self.list_window(&ctx);
        self.print_window(&ctx);
        self.zoom_window(&ctx);
        self.assoc_window(&ctx);
        self.settings_window(&ctx);
        self.bookmarks_choice_window(&ctx);
        self.input_window(&ctx);
        self.end_window(&ctx);
        self.jump_window(&ctx);
        self.bookmarks_window(&ctx);
        self.slide_window(&ctx);
        self.file_windows(&ctx, frame);
        if let Some(topic) = dialog::take_help(&ctx) {
            self.open_help(&ctx, Some(topic));
        }

        for a in actions {
            self.apply(&ctx, a);
        }
        self.follow_manga(&ctx);
        self.start_asked_slide(&ctx);
        self.advance_slide(&ctx);
        self.fit_window_to_image(&ctx);
        self.load_source(&ctx);
        self.refresh_prescaled(&ctx);
        self.load_all_fonts(&ctx);
        self.follow_explorer(&ctx);
        self.follow_folder(&ctx);
        self.follow_bookmarks(&ctx);
        self.update_title(&ctx);
        self.save_when_settled(&ctx);
        self.hide_idle_cursor(&ctx);
    }

    fn on_exit(&mut self) {
        // これから渡されるものは開けないので、先に断るようにする。
        self.inbox = None;
        // 自動スライドで全画面にしていただけなら、次は全画面で始めない。
        if self.slide.as_ref().is_some_and(|s| s.entered_fullscreen) {
            self.settings.window_fullscreen = false;
        }
        self.sync_allow_multiple();
        self.remember_shown();
        source::release_clipboard();
        let last = self.list.current().filter(|p| !source::is_unsaved(p));
        let last = last.map(Path::to_path_buf);
        self.settings.last_file = last.filter(|_| self.settings.open_last_file);
        if let Some(saver) = &mut self.saver
            && let Err(e) = saver.save_now(&self.settings)
        {
            let reason = e.to_string();
            let message = self
                .i18n
                .tr_args("warn-settings-save", &[("reason", &reason)]);
            crate::write_error_log(&message);
        }
        // 保存が済んでから消す（消えたのを見てすぐ開き直しても、保存した状態で開く）。
        #[cfg(windows)]
        crate::first_paint::hide_window();
    }
}

/// 設定から決まる、倍率と置き方の条件。
pub fn fit_of(s: &Settings, fullscreen: bool) -> Fit {
    Fit {
        mode: s.display_mode,
        option: s.fit_option,
        max_enlarge: (s.fit_max_enlarge_percent > 0)
            .then_some(s.fit_max_enlarge_percent as f32 / 100.0),
        // 全画面では常に中央に置く。
        center: s.center_image || fullscreen,
        right_to_left: s.manga.is_reversed(),
        scale_area: None,
    }
}

/// 読み込みのときに済ませた縮小が、今の表示にそのまま使えるか（縮小が要らないときも true）。
fn is_prescaled_for(img: &LoadedImage, prescale: &PrescaleFn) -> bool {
    prescale(img.width, img.height)
        .is_none_or(|want| img.prescaled.as_ref().is_some_and(|s| s.key.params == want))
}

/// 前と後ろに、それぞれ先読みする枚数。大きい画像では、メモリの目安に収まるよう減らす（少なくとも1枚）。
/// `bytes` は1枚あたりの大きさ（まだ分からなければ 0）。
fn prefetch_range(bytes: u64) -> usize {
    if bytes == 0 {
        return 1;
    }
    ((PREFETCH_BYTES / bytes / 2) as usize).clamp(1, PREFETCH_RANGE)
}

/// 先読みする位置（今の位置からの差）。進む向きを優先し、反対側はその少しあとに挟む
/// （+1, +2, -1, +3, -2, -3）。
fn neighbor_offsets(direction: isize, range: usize) -> impl Iterator<Item = isize> {
    let range = range as isize;
    (1..=range + 1)
        .flat_map(move |d| [(d <= range).then_some(d), (d > 1).then_some(1 - d)])
        .flatten()
        .map(move |d| d * direction)
}

/// `at` が `from` と `target` の間（両端を除く）にあるか。
fn is_between(from: usize, at: usize, target: usize) -> bool {
    (from < at && at < target) || (target < at && at < from)
}

/// 透明な部分の背景にする、2×2 の市松模様（くり返して貼る）。
fn make_checker(ctx: &egui::Context, a: [u8; 3], b: [u8; 3]) -> TextureHandle {
    let px = |c: [u8; 3]| [c[0], c[1], c[2], 0xff];
    let data: Vec<u8> = [px(a), px(b), px(b), px(a)].concat();
    ctx.load_texture(
        "checker",
        ColorImage::from_rgba_unmultiplied([2, 2], &data),
        TextureOptions {
            wrap_mode: egui::TextureWrapMode::Repeat,
            ..TextureOptions::NEAREST
        },
    )
}

/// 画面の画素にそろえて、ぼやけを防ぐ。
/// テクスチャの全体。
const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// 拡大縮小した結果が使えるか（同じ大きさ・方式で、見えている範囲を覆っている）。
fn fits(scaled: &Scaled, img: &LoadedImage, plan: &ScalePlan) -> bool {
    scaled.key.path == img.path
        && scaled.key.version == img.version
        && same_view(&scaled.key.params, plan)
}

/// 同じ大きさ・方式で、見えている範囲を覆っているか。
fn same_view(p: &Params, plan: &ScalePlan) -> bool {
    let want = &plan.params;
    let r = p.region;
    let [vx0, vy0, vx1, vy1] = plan.visible;
    p.dst_width == want.dst_width
        && p.dst_height == want.dst_height
        && p.method == want.method
        && p.linear_light == want.linear_light
        && r.x <= vx0
        && r.y <= vy0
        && r.x + r.width >= vx1
        && r.y + r.height >= vy1
}

/// 拡大縮小した結果を描く。`rect` は、画像全体の場所。
fn draw_region(painter: &egui::Painter, scaled: &Scaled, rect: Rect, ppp: f32) {
    let r = scaled.key.params.region;
    let min = rect.min + vec2(r.x as f32, r.y as f32) / ppp;
    let size = vec2(r.width as f32, r.height as f32) / ppp;
    let at = Rect::from_min_size(min, size);
    painter.image(scaled.texture.id(), at, WHOLE, Color32::WHITE);
}

/// 用意してある縮めた段のうち、合うものを GPU で伸び縮みさせて描く。
fn draw_level(painter: &egui::Painter, img: &LoadedImage, rect: Rect, ppp: f32) {
    let frame = &img.frames[0];
    let scale = rect.width() * ppp / img.width as f32;
    let level = view::pick_level(scale, img.base_level, img.base_level + frame.textures.len());
    let texture = &frame.textures[level - img.base_level];
    painter.image(texture.id(), rect, WHOLE, Color32::WHITE);
}

pub fn snap_rect(r: Rect, ppp: f32) -> Rect {
    let s = |v: f32| (v * ppp).round() / ppp;
    Rect::from_min_max(pos2(s(r.min.x), s(r.min.y)), pos2(s(r.max.x), s(r.max.y)))
}

/// 右クリックなどで出すメニュー。
fn popup_id() -> egui::Id {
    egui::Id::unique("popup_menu")
}

/// 押し続けたとき、くり返す機能か。オン・オフの切り替えなどは、1回だけにする。
fn repeats(action: Action) -> bool {
    use Action::*;
    matches!(
        action,
        Next | Prev
            | LeftFile
            | RightFile
            | OneBack
            | OneForward
            | SkipNext
            | SkipPrev
            | ScrollReading(..)
            | ZoomIn
            | ZoomOut
            | Scroll(..)
            | AnimNextFrame
            | AnimPrevFrame
            | Undo
            | Redo
    )
}

/// その場かぎりの乱数（並べ替えや、ファイルを選ぶのに使う）。
fn random_number() -> u64 {
    use std::hash::{BuildHasher, RandomState};
    // RandomState は、作るたびに違う種を持つ。
    RandomState::new().hash_one(0)
}

/// その土地の時刻での、日付と時刻。
pub fn local_time(t: std::time::SystemTime) -> Option<String> {
    let t = jiff::Timestamp::try_from(t).ok()?;
    let local = t.to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(local.strftime("%Y-%m-%d %H:%M").to_string())
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 入力欄を選んで全体を選択し、キーを1つ押したあとの中身と、アプリへの貼り付けの頼み。
    fn press_in_text_edit(key: Key, modifiers: Modifiers) -> (String, bool) {
        let ctx = egui::Context::default();
        let mut text = "abc".to_owned();
        let mut paste = false;
        for step in 0..3 {
            let mut input = egui::RawInput::default();
            if step == 2 {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                });
            }
            let mut output = ctx.run_ui(input, |ui| {
                clipboard_events(ui.ctx(), true);
                let response = ui.text_edit_singleline(&mut text);
                if step == 0 {
                    focus_number(ui.ctx(), &response);
                }
            });
            output.textures_delta.clear();
            paste |= output.viewport_output.values().any(|v| {
                v.commands
                    .iter()
                    .any(|c| matches!(c, ViewportCommand::RequestPaste))
            });
        }
        (text, paste)
    }

    /// 押し続けて、次々に消えてはいけない。
    #[test]
    fn deleting_does_not_repeat() {
        assert!(!repeats(Action::DeleteFile));
        assert!(!repeats(Action::DeleteForever));
    }

    #[test]
    fn clipboard_keys_work_in_text_edits() {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let press = press_in_text_edit;
        assert_eq!(press(Key::X, ctrl), (String::new(), false));
        assert_eq!(press(Key::Delete, Modifiers::SHIFT), (String::new(), false));
        assert_eq!(press(Key::C, ctrl), ("abc".to_owned(), false));
        assert_eq!(press(Key::V, ctrl), ("abc".to_owned(), true));
        assert_eq!(
            press(Key::Insert, Modifiers::SHIFT),
            ("abc".to_owned(), true)
        );
    }

    #[test]
    fn prefetch_count_follows_image_size() {
        assert_eq!(prefetch_range(0), 1);
        assert_eq!(prefetch_range(1920 * 1280 * 4), PREFETCH_RANGE);
        assert_eq!(prefetch_range(6000 * 4000 * 4), PREFETCH_RANGE);
        assert_eq!(prefetch_range(8000 * 6000 * 4), 2);
        assert_eq!(prefetch_range(20000 * 20000 * 4), 1);
        let v: Vec<_> = neighbor_offsets(1, 3).collect();
        assert_eq!(v, [1, 2, -1, 3, -2, -3]);
        let v: Vec<_> = neighbor_offsets(-1, 1).collect();
        assert_eq!(v, [-1, 1]);
    }

    #[test]
    fn images_on_the_way() {
        assert!(is_between(1, 3, 5));
        assert!(is_between(5, 3, 1));
        assert!(!is_between(1, 5, 5));
        assert!(!is_between(1, 0, 5), "逆戻りはしない");
        assert!(!is_between(1, 6, 5), "行き過ぎない");
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }
}
