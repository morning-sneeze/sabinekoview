//! 操作の一覧と、キーやマウスに割り当てられる機能（シート No.174〜No.181）。

use crate::adjust::Preset;
use crate::edit::Quick;
use crate::file_list::SortKey;
use crate::folder_nav::FolderMove;
use crate::input_dialog::InputTab;
use crate::resample::Method;
use crate::select::Unit;
use crate::settings::{LanguageSetting, Settings, ThumbSize};
use crate::theme::ThemeSetting;
use crate::view::{DisplayMode, FitOption, RotateOption};
use crate::wallpaper::Placement;

/// メニューやキーから起こす操作。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// 「開く」の画面を出す。
    ShowOpen,
    ShowRename,
    /// 移動・コピーのダイアログを出す。
    ShowTransfer(Transfer),
    /// 登録したフォルダー（0 から）へ、ダイアログを出さずに移動・コピーする。
    TransferTo(Transfer, u8),
    /// 設定に従って削除する。
    DeleteFile,
    /// ごみ箱に入れずに、直接削除する。
    DeleteForever,
    /// もう1つ起動して、クリップボードの画像を開く。
    PasteImage,
    /// 上書き保存、名前を付けて保存。
    Save,
    SaveAs,
    /// 元に戻す、やり直し。
    Undo,
    Redo,
    /// ダイアログを出さずに行う加工。
    Edit(Quick),
    /// 拡大縮小、画像サイズ、角度を決めた回転の画面を出す。
    ShowResize,
    ShowCanvas,
    ShowRotate,
    /// ダイアログを出さずに行う、色の調整など。
    Adjust(Preset),
    /// レベル、明るさ、色合い、アンシャープマスク、ガウスぼかしの画面を出す。
    ShowLevels,
    ShowBrightness,
    ShowHue,
    ShowSharpen,
    ShowBlur,
    /// 選択モードにする・やめる。
    ToggleSelect,
    /// 選択範囲を数値で決める画面を出す。
    ShowSelect,
    SetSelectUnit(Unit),
    /// 選択範囲（コピーは、無ければ全体）とクリップボード。
    Cut,
    CopyImage,
    Paste,
    /// 選択範囲の外を捨てる。
    Crop,
    /// 新しい画像を作る画面を出す。
    ShowNew,
    /// クリップボードの画像を、このウィンドウで開く。
    PasteNew,
    CloseImage,
    /// 印刷の画面を出す。
    ShowPrint,
    /// もう1つ起動する。
    NewWindow(NewWindow),
    /// 登録したアプリ（0 から）で開く。
    OpenWith(u8),
    /// 「他のアプリの設定」を出す。
    ShowApps,
    /// 名前や場所を、クリップボードに入れる。
    CopyName(NameKind),
    Next,
    Prev,
    /// 前・次のファイル。漫画モード（右から左）のときは逆。
    LeftFile,
    RightFile,
    First,
    Last,
    /// 漫画モードでも、1つだけ戻る・進む。
    OneBack,
    OneForward,
    SkipNext,
    SkipPrev,
    /// 一覧の、この位置（0 から）のファイルへ。
    GoTo(usize),
    /// サムネイルの一覧を、画像の代わりに出す・閉じる。
    ToggleGrid,
    /// 画面の下に、サムネイルを並べて出す・隠す。
    ToggleStrip,
    SetThumbSize(ThumbSize),
    /// 画像の情報を右に出す・隠す。
    ToggleInfo,
    RandomFile,
    Folder(FolderMove),
    ShowJump,
    /// 自動スライドのダイアログを出す。動いていれば止める。
    ShowSlide,
    /// ダイアログを出さずに、自動スライドを始める・止める。
    ToggleSlide,
    /// 履歴の、この番号のフォルダーを開く。
    OpenHistory(usize),
    ClearHistory,
    /// 表示中のファイルに、しおりを付ける。
    AddBookmark,
    /// しおりの一覧を出す。
    ShowBookmarks,
    /// この番号のしおりを開く。
    OpenBookmark(usize),
    /// 表示中のファイルを読み直す。
    Reload,
    /// 一覧を読み直す。
    RefreshList,
    SetSort(SortKey),
    /// 今のフォルダーを開いているエクスプローラーの並び順にする。
    SortLikeExplorer,
    ToggleSortReverse,
    ToggleSortNatural,
    ZoomIn,
    ZoomOut,
    /// 元のサイズなら合わせ、そうでなければ元のサイズにする。
    ToggleOriginalFit,
    /// ウィンドウに合わせていれば元のサイズ、そうでなければ合わせる。
    ToggleFitOriginal,
    OriginalSize,
    FitToWindow,
    Scroll(ScrollDir, ScrollAmount),
    /// 左右のスクロール。漫画モード（右から左）のときは逆。
    ScrollReading(ScrollDir, ScrollAmount),
    /// 画像の左上から見た位置（0〜2 の、横と縦）を出す。
    ScrollTo(u8, u8),
    /// メニューを、カーソルの位置に出す。
    Popup(Menu),
    SetDisplayMode(DisplayMode),
    SetFitOption(FitOption),
    SetRotate(RotateOption),
    ToggleHoverScroll,
    ToggleManga,
    /// 漫画モードで、右から左に読む（false なら左から右）。
    SetRightToLeft(bool),
    ToggleSingleLandscape,
    ToggleSingleFirst,
    ToggleZoomLock,
    ToggleCenterImage,
    ShowZoomDialog,
    WindowRestore,
    WindowMinimize,
    WindowMaximize,
    ToggleAlwaysOnTop,
    ToggleCaption,
    ToggleCenterWindow,
    ToggleRestoreState,
    ToggleCaptionFullPath,
    ToggleFilenameFullscreen,
    ToggleFilenameNoCaption,
    ToggleHideCursor,
    ToggleFullscreen,
    LeaveFullscreen,
    ToggleMenuBar,
    ToggleStatusBar,
    ToggleToolbar,
    ToggleScrollBars,
    ToggleToolbarCenter,
    ToggleToolbarLarge,
    ToggleAutoBars,
    ToggleToolbarMinWidth,
    ToggleInterpolate,
    ToggleAnimate,
    ToggleInterpolateOut,
    ToggleLinearLight,
    SetMethod(MethodSlot, Method),
    ToggleAnimKeepTime,
    /// ほかの画像から戻ってきたとき、アニメーションを続きから（オフなら先頭から）再生する。
    SetAnimResume(bool),
    /// アニメーションの一時停止・再開。
    ToggleAnimPause,
    /// 一時停止して、次のフレーム・前のフレームを出す。
    AnimNextFrame,
    AnimPrevFrame,
    SetTheme(ThemeSetting),
    SetLanguage(LanguageSetting),
    ShowAbout,
    /// ヘルプをブラウザーで開く。
    ShowHelp,
    /// 「キーとマウスの一覧」を出す。
    ShowInputList,
    ShowSettings,
    /// キーとマウスの設定を、このタブで開く。
    ShowInput(InputTab),
    ShowAssoc,
    /// 表示中の画像を壁紙にする。
    SetWallpaper(Placement),
    /// 壁紙のために置いた画像を消す。
    RemoveWallpaper,
    Exit,
}

impl Action {
    /// 名前だけでは分かりにくい機能の、説明の翻訳ファイルの名前。
    pub fn note(self) -> Option<&'static str> {
        match self {
            Action::Folder(FolderMove::Next | FolderMove::Prev) => Some("menu-list-folder-note"),
            Action::Folder(FolderMove::NextSibling | FolderMove::PrevSibling) => {
                Some("menu-list-sibling-note")
            }
            Action::ToggleSingleFirst => Some("menu-manga-single-first-note"),
            _ => None,
        }
    }
}

/// もう1つ起動して、開くもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewWindow {
    Blank,
    /// 表示中のファイル。
    SameFile,
    /// 表示中の画像（クリップボードで渡す）。
    SendImage,
}

impl NewWindow {
    pub const ALL: [(NewWindow, &'static str); 3] = [
        (NewWindow::Blank, "menu-new-window-blank"),
        (NewWindow::SameFile, "menu-new-window-file"),
        (NewWindow::SendImage, "menu-new-window-image"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transfer {
    Move,
    Copy,
}

/// クリップボードに入れるもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameKind {
    File,
    FilePath,
    Folder,
    FolderPath,
}

impl NameKind {
    pub const ALL: [(NameKind, &'static str); 4] = [
        (NameKind::File, "menu-copy-file-name"),
        (NameKind::FilePath, "menu-copy-file-path"),
        (NameKind::Folder, "menu-copy-folder-name"),
        (NameKind::FolderPath, "menu-copy-folder-path"),
    ];
}

/// キーでスクロールする向き（見える範囲を動かす向き）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrollDir {
    Left,
    Right,
    Up,
    Down,
}

/// キーでスクロールする量。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrollAmount {
    /// 少し（表示領域の 1/10）
    Small,
    /// 表示領域の半分
    Half,
    /// 端まで
    End,
    /// 設定の「ホイールのスクロール量」
    Wheel,
}

/// 拡大縮小の方式を決める場面。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MethodSlot {
    WindowShrink,
    WindowEnlarge,
    FullscreenShrink,
    FullscreenEnlarge,
}

impl MethodSlot {
    pub const ALL: [(MethodSlot, &'static str); 4] = [
        (MethodSlot::WindowShrink, "menu-method-window-shrink"),
        (MethodSlot::WindowEnlarge, "menu-method-window-enlarge"),
        (
            MethodSlot::FullscreenShrink,
            "menu-method-fullscreen-shrink",
        ),
        (
            MethodSlot::FullscreenEnlarge,
            "menu-method-fullscreen-enlarge",
        ),
    ];

    pub fn get(self, s: &Settings) -> Method {
        match self {
            MethodSlot::WindowShrink => s.window_shrink,
            MethodSlot::WindowEnlarge => s.window_enlarge,
            MethodSlot::FullscreenShrink => s.fullscreen_shrink,
            MethodSlot::FullscreenEnlarge => s.fullscreen_enlarge,
        }
    }

    pub fn set(self, s: &mut Settings, m: Method) {
        match self {
            MethodSlot::WindowShrink => s.window_shrink = m,
            MethodSlot::WindowEnlarge => s.window_enlarge = m,
            MethodSlot::FullscreenShrink => s.fullscreen_shrink = m,
            MethodSlot::FullscreenEnlarge => s.fullscreen_enlarge = m,
        }
    }
}

/// メニュー。右クリックメニュー（親）と、その中のメニュー（子・孫）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Menu {
    Root,
    File,
    NewWindow,
    OpenWith,
    Edit,
    SelectUnit,
    Sharpness,
    /// 「画像」。
    Image,
    CopyName,
    View,
    List,
    Other,
    /// 「壁紙にする」。
    Wallpaper,
    History,
    Bookmarks,
    Zoom,
    DisplayOption,
    FitOption,
    RotateOption,
    Quality,
    Manga,
    Thumbnails,
    Method,
    Animation,
    Bars,
    ToolbarOption,
    Window,
    Sort,
    Theme,
    Language,
}

impl Menu {
    /// 右クリックメニューとメニューバーに並ぶもの。
    pub const TOP: [Menu; 6] = [
        Menu::File,
        Menu::Edit,
        Menu::Image,
        Menu::View,
        Menu::List,
        Menu::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Menu::Root => "menu-root",
            Menu::File => "menu-file",
            Menu::NewWindow => "menu-new-window",
            Menu::OpenWith => "menu-open-with",
            Menu::Edit => "menu-edit",
            Menu::SelectUnit => "menu-edit-select-unit",
            Menu::Sharpness => "menu-image-sharpness",
            Menu::Image => "menu-image",
            Menu::CopyName => "menu-copy-name",
            Menu::View => "menu-view",
            Menu::List => "menu-list",
            Menu::Other => "menu-other",
            Menu::Wallpaper => "menu-wallpaper",
            Menu::History => "menu-file-history",
            Menu::Bookmarks => "menu-bookmarks",
            Menu::Zoom => "menu-view-zoom",
            Menu::Quality => "menu-view-quality",
            Menu::Bars => "menu-view-bars",
            Menu::DisplayOption => "menu-view-display-option",
            Menu::FitOption => "menu-view-fit-option",
            Menu::RotateOption => "menu-view-rotate-option",
            Menu::Manga => "menu-view-manga",
            Menu::Thumbnails => "menu-thumbnails",
            Menu::Method => "menu-method",
            Menu::Animation => "menu-view-animation",
            Menu::ToolbarOption => "menu-view-toolbar-options",
            Menu::Window => "menu-window",
            Menu::Sort => "menu-sort",
            Menu::Theme => "menu-other-theme",
            Menu::Language => "menu-other-language",
        }
    }
}

/// 割り当ての画面での、機能のまとまり。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    File,
    Registered,
    Apps,
    Edit,
    Image,
    List,
    View,
    Window,
    Manga,
    Animation,
    Other,
    Scroll,
    Position,
    Popup,
}

impl Group {
    pub const ALL: [Group; 14] = [
        Group::File,
        Group::Registered,
        Group::Apps,
        Group::Edit,
        Group::Image,
        Group::List,
        Group::View,
        Group::Window,
        Group::Manga,
        Group::Animation,
        Group::Other,
        Group::Scroll,
        Group::Position,
        Group::Popup,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Group::File => "menu-file",
            Group::Registered => "group-registered",
            Group::Apps => "menu-open-with",
            Group::Edit => "menu-edit",
            Group::Image => "menu-image",
            Group::List => "menu-list",
            Group::View => "menu-view",
            Group::Window => "menu-window",
            Group::Manga => "menu-view-manga",
            Group::Animation => "menu-view-animation",
            Group::Other => "menu-other",
            Group::Scroll => "group-scroll",
            Group::Position => "group-position",
            Group::Popup => "group-popup",
        }
    }
}

/// キーやマウスに割り当てられる機能。
pub struct Command {
    /// 設定ファイルに書く名前。変えると、割り当てを直した人の設定が効かなくなる。
    pub id: &'static str,
    /// 翻訳ファイルの名前。
    pub label: &'static str,
    pub group: Group,
    pub action: Action,
    /// 既定のキー（MassiGra 0.45 に合わせる）。先頭のものを、メニューに出す。
    pub keys: &'static [&'static str],
}

/// 割り当てられる機能のすべて。割り当ての画面には、この順に並べる。
pub static COMMANDS: &[Command] = {
    use Action as A;
    use ScrollAmount::{End, Half, Small, Wheel};
    use ScrollDir::{Down, Left, Right, Up};
    const fn c(
        group: Group,
        id: &'static str,
        label: &'static str,
        action: Action,
        keys: &'static [&'static str],
    ) -> Command {
        Command {
            id,
            label,
            group,
            action,
            keys,
        }
    }
    &[
        c(Group::File, "open", "menu-file-open", A::ShowOpen, &["O"]),
        c(
            Group::File,
            "reload",
            "menu-file-reload",
            A::Reload,
            &["Shift+R"],
        ),
        c(Group::File, "save", "menu-file-save", A::Save, &["Ctrl+S"]),
        c(
            Group::File,
            "save_as",
            "menu-file-save-as",
            A::SaveAs,
            &["S"],
        ),
        c(
            Group::File,
            "rename",
            "menu-file-rename",
            A::ShowRename,
            &["F2"],
        ),
        c(
            Group::File,
            "move",
            "menu-file-move",
            A::ShowTransfer(Transfer::Move),
            &["F7"],
        ),
        c(
            Group::File,
            "copy",
            "menu-file-copy",
            A::ShowTransfer(Transfer::Copy),
            &["F8"],
        ),
        c(
            Group::File,
            "delete",
            "menu-file-delete",
            A::DeleteFile,
            &["Delete"],
        ),
        c(
            Group::File,
            "delete_forever",
            "command-delete-forever",
            A::DeleteForever,
            &["Shift+Delete"],
        ),
        c(
            Group::File,
            "paste_image",
            "menu-paste-image",
            A::PasteImage,
            &[],
        ),
        c(
            Group::File,
            "print",
            "menu-print",
            A::ShowPrint,
            &["Ctrl+P"],
        ),
        c(
            Group::File,
            "new_window_blank",
            "command-new-window-blank",
            A::NewWindow(NewWindow::Blank),
            &[],
        ),
        c(
            Group::File,
            "new_window_file",
            "command-new-window-file",
            A::NewWindow(NewWindow::SameFile),
            &[],
        ),
        c(
            Group::File,
            "new_window_image",
            "command-new-window-image",
            A::NewWindow(NewWindow::SendImage),
            &[],
        ),
        c(
            Group::File,
            "add_bookmark",
            "menu-bookmark-add",
            A::AddBookmark,
            &["B"],
        ),
        c(
            Group::File,
            "bookmarks",
            "menu-bookmark-list",
            A::ShowBookmarks,
            &["Shift+B"],
        ),
        c(Group::File, "exit", "menu-file-exit", A::Exit, &["Escape"]),
        c(
            Group::Registered,
            "move_to_1",
            "command-move-to-1",
            A::TransferTo(Transfer::Move, 0),
            &[],
        ),
        c(
            Group::Registered,
            "move_to_2",
            "command-move-to-2",
            A::TransferTo(Transfer::Move, 1),
            &[],
        ),
        c(
            Group::Registered,
            "move_to_3",
            "command-move-to-3",
            A::TransferTo(Transfer::Move, 2),
            &[],
        ),
        c(
            Group::Registered,
            "move_to_4",
            "command-move-to-4",
            A::TransferTo(Transfer::Move, 3),
            &[],
        ),
        c(
            Group::Registered,
            "move_to_5",
            "command-move-to-5",
            A::TransferTo(Transfer::Move, 4),
            &[],
        ),
        c(
            Group::Registered,
            "move_to_6",
            "command-move-to-6",
            A::TransferTo(Transfer::Move, 5),
            &[],
        ),
        c(
            Group::Registered,
            "move_to_7",
            "command-move-to-7",
            A::TransferTo(Transfer::Move, 6),
            &[],
        ),
        c(
            Group::Registered,
            "move_to_8",
            "command-move-to-8",
            A::TransferTo(Transfer::Move, 7),
            &[],
        ),
        c(
            Group::Registered,
            "move_to_9",
            "command-move-to-9",
            A::TransferTo(Transfer::Move, 8),
            &[],
        ),
        c(
            Group::Registered,
            "move_to_10",
            "command-move-to-10",
            A::TransferTo(Transfer::Move, 9),
            &[],
        ),
        c(
            Group::Registered,
            "copy_to_1",
            "command-copy-to-1",
            A::TransferTo(Transfer::Copy, 0),
            &[],
        ),
        c(
            Group::Registered,
            "copy_to_2",
            "command-copy-to-2",
            A::TransferTo(Transfer::Copy, 1),
            &[],
        ),
        c(
            Group::Registered,
            "copy_to_3",
            "command-copy-to-3",
            A::TransferTo(Transfer::Copy, 2),
            &[],
        ),
        c(
            Group::Registered,
            "copy_to_4",
            "command-copy-to-4",
            A::TransferTo(Transfer::Copy, 3),
            &[],
        ),
        c(
            Group::Registered,
            "copy_to_5",
            "command-copy-to-5",
            A::TransferTo(Transfer::Copy, 4),
            &[],
        ),
        c(
            Group::Registered,
            "copy_to_6",
            "command-copy-to-6",
            A::TransferTo(Transfer::Copy, 5),
            &[],
        ),
        c(
            Group::Registered,
            "copy_to_7",
            "command-copy-to-7",
            A::TransferTo(Transfer::Copy, 6),
            &[],
        ),
        c(
            Group::Registered,
            "copy_to_8",
            "command-copy-to-8",
            A::TransferTo(Transfer::Copy, 7),
            &[],
        ),
        c(
            Group::Registered,
            "copy_to_9",
            "command-copy-to-9",
            A::TransferTo(Transfer::Copy, 8),
            &[],
        ),
        c(
            Group::Registered,
            "copy_to_10",
            "command-copy-to-10",
            A::TransferTo(Transfer::Copy, 9),
            &[],
        ),
        c(
            Group::Apps,
            "open_with_1",
            "command-open-with-1",
            A::OpenWith(0),
            &["Ctrl+1"],
        ),
        c(
            Group::Apps,
            "open_with_2",
            "command-open-with-2",
            A::OpenWith(1),
            &["Ctrl+2"],
        ),
        c(
            Group::Apps,
            "open_with_3",
            "command-open-with-3",
            A::OpenWith(2),
            &["Ctrl+3"],
        ),
        c(
            Group::Apps,
            "open_with_4",
            "command-open-with-4",
            A::OpenWith(3),
            &["Ctrl+4"],
        ),
        c(
            Group::Apps,
            "open_with_5",
            "command-open-with-5",
            A::OpenWith(4),
            &["Ctrl+5"],
        ),
        c(
            Group::Apps,
            "open_with_6",
            "command-open-with-6",
            A::OpenWith(5),
            &["Ctrl+6"],
        ),
        c(
            Group::Apps,
            "open_with_7",
            "command-open-with-7",
            A::OpenWith(6),
            &["Ctrl+7"],
        ),
        c(
            Group::Apps,
            "open_with_8",
            "command-open-with-8",
            A::OpenWith(7),
            &["Ctrl+8"],
        ),
        c(
            Group::Apps,
            "open_with_9",
            "command-open-with-9",
            A::OpenWith(8),
            &["Ctrl+9"],
        ),
        c(
            Group::Apps,
            "app_settings",
            "menu-app-settings",
            A::ShowApps,
            &[],
        ),
        c(Group::Edit, "undo", "menu-edit-undo", A::Undo, &["Ctrl+Z"]),
        c(
            Group::Edit,
            "redo",
            "menu-edit-redo",
            A::Redo,
            &["Ctrl+Y", "Ctrl+Shift+Z"],
        ),
        c(
            Group::Edit,
            "select_mode",
            "menu-edit-select",
            A::ToggleSelect,
            &["Ctrl+Space"],
        ),
        c(
            Group::Edit,
            "select_dialog",
            "menu-edit-select-dialog",
            A::ShowSelect,
            &[],
        ),
        c(
            Group::Edit,
            "cut_image",
            "menu-edit-cut",
            A::Cut,
            &["Ctrl+X"],
        ),
        c(
            Group::Edit,
            "copy_image",
            "menu-edit-copy",
            A::CopyImage,
            &["Ctrl+C"],
        ),
        c(
            Group::Edit,
            "paste",
            "menu-edit-paste",
            A::Paste,
            &["Ctrl+V"],
        ),
        c(Group::Edit, "crop", "menu-edit-crop", A::Crop, &[]),
        c(Group::Edit, "new_image", "menu-edit-new", A::ShowNew, &[]),
        c(
            Group::Edit,
            "paste_new",
            "menu-edit-paste-new",
            A::PasteNew,
            &[],
        ),
        c(
            Group::Edit,
            "close_image",
            "menu-edit-close",
            A::CloseImage,
            &["D"],
        ),
        c(
            Group::Edit,
            "copy_file_name",
            "menu-copy-file-name",
            A::CopyName(NameKind::File),
            &["Ctrl+N"],
        ),
        c(
            Group::Edit,
            "copy_file_path",
            "menu-copy-file-path",
            A::CopyName(NameKind::FilePath),
            &["Ctrl+Shift+N"],
        ),
        c(
            Group::Edit,
            "copy_folder_name",
            "menu-copy-folder-name",
            A::CopyName(NameKind::Folder),
            &["Alt+N"],
        ),
        c(
            Group::Edit,
            "copy_folder_path",
            "menu-copy-folder-path",
            A::CopyName(NameKind::FolderPath),
            &["Alt+Shift+N"],
        ),
        c(
            Group::Image,
            "turn_left",
            Quick::TurnLeft.label(),
            A::Edit(Quick::TurnLeft),
            &["L"],
        ),
        c(
            Group::Image,
            "turn_right",
            Quick::TurnRight.label(),
            A::Edit(Quick::TurnRight),
            &["R"],
        ),
        c(
            Group::Image,
            "flip_vertical",
            Quick::FlipVertical.label(),
            A::Edit(Quick::FlipVertical),
            &["V"],
        ),
        c(
            Group::Image,
            "flip_horizontal",
            Quick::FlipHorizontal.label(),
            A::Edit(Quick::FlipHorizontal),
            &["H"],
        ),
        c(
            Group::Image,
            "rotate",
            "menu-image-rotate",
            A::ShowRotate,
            &[],
        ),
        c(
            Group::Image,
            "resize",
            "menu-image-resize",
            A::ShowResize,
            &["Ctrl+R"],
        ),
        c(
            Group::Image,
            "canvas",
            "menu-image-canvas",
            A::ShowCanvas,
            &[],
        ),
        c(
            Group::Image,
            "auto_contrast",
            Preset::AutoContrast.label(),
            A::Adjust(Preset::AutoContrast),
            &[],
        ),
        c(
            Group::Image,
            "auto_levels",
            Preset::AutoLevels.label(),
            A::Adjust(Preset::AutoLevels),
            &[],
        ),
        c(
            Group::Image,
            "levels",
            "menu-image-levels",
            A::ShowLevels,
            &["Ctrl+L"],
        ),
        c(
            Group::Image,
            "brightness",
            "menu-image-brightness",
            A::ShowBrightness,
            &["Ctrl+B"],
        ),
        c(Group::Image, "hue", "menu-image-hue", A::ShowHue, &[]),
        c(
            Group::Image,
            "invert",
            Preset::Invert.label(),
            A::Adjust(Preset::Invert),
            &[],
        ),
        c(
            Group::Image,
            "gray",
            Preset::Gray.label(),
            A::Adjust(Preset::Gray),
            &[],
        ),
        c(
            Group::Image,
            "sharpen_weak",
            Preset::SharpenWeak.label(),
            A::Adjust(Preset::SharpenWeak),
            &[],
        ),
        c(
            Group::Image,
            "sharpen_strong",
            Preset::SharpenStrong.label(),
            A::Adjust(Preset::SharpenStrong),
            &[],
        ),
        c(
            Group::Image,
            "sharpen_edges",
            Preset::SharpenEdges.label(),
            A::Adjust(Preset::SharpenEdges),
            &[],
        ),
        c(
            Group::Image,
            "sharpen",
            "menu-image-sharpen",
            A::ShowSharpen,
            &[],
        ),
        c(
            Group::Image,
            "blur_weak",
            Preset::BlurWeak.label(),
            A::Adjust(Preset::BlurWeak),
            &[],
        ),
        c(
            Group::Image,
            "blur_strong",
            Preset::BlurStrong.label(),
            A::Adjust(Preset::BlurStrong),
            &[],
        ),
        c(
            Group::Image,
            "blur_soft",
            Preset::BlurSoft.label(),
            A::Adjust(Preset::BlurSoft),
            &[],
        ),
        c(Group::Image, "blur", "menu-image-blur", A::ShowBlur, &[]),
        c(
            Group::List,
            "prev",
            "menu-list-prev",
            A::Prev,
            &["Backspace", "Num."],
        ),
        c(
            Group::List,
            "next",
            "menu-list-next",
            A::Next,
            &["Space", "Num0"],
        ),
        c(
            Group::List,
            "skip_prev",
            "menu-list-skip-prev",
            A::SkipPrev,
            &["Ctrl+PageUp"],
        ),
        c(
            Group::List,
            "skip_next",
            "menu-list-skip-next",
            A::SkipNext,
            &["Ctrl+PageDown"],
        ),
        c(
            Group::List,
            "first",
            "menu-list-first",
            A::First,
            &["Ctrl+Home"],
        ),
        c(
            Group::List,
            "last",
            "menu-list-last",
            A::Last,
            &["Ctrl+End"],
        ),
        c(
            Group::List,
            "random_file",
            "command-random-file",
            A::RandomFile,
            &["Ctrl+M"],
        ),
        c(
            Group::List,
            "prev_folder",
            "menu-list-prev-folder",
            A::Folder(FolderMove::Prev),
            &["Up"],
        ),
        c(
            Group::List,
            "next_folder",
            "menu-list-next-folder",
            A::Folder(FolderMove::Next),
            &["Down"],
        ),
        c(
            Group::List,
            "prev_sibling",
            "menu-list-prev-sibling",
            A::Folder(FolderMove::PrevSibling),
            &["Ctrl+Up"],
        ),
        c(
            Group::List,
            "next_sibling",
            "menu-list-next-sibling",
            A::Folder(FolderMove::NextSibling),
            &["Ctrl+Down"],
        ),
        c(
            Group::List,
            "parent_folder",
            "menu-list-parent",
            A::Folder(FolderMove::Parent),
            &["Ctrl+Backspace"],
        ),
        c(Group::List, "jump", "menu-list-jump", A::ShowJump, &["J"]),
        c(
            Group::List,
            "slide",
            "menu-list-slide",
            A::ShowSlide,
            &["A"],
        ),
        c(
            Group::List,
            "slide_now",
            "command-slide-now",
            A::ToggleSlide,
            &["Shift+A"],
        ),
        c(
            Group::List,
            "refresh_list",
            "menu-list-refresh",
            A::RefreshList,
            &["F5"],
        ),
        c(
            Group::List,
            "sort_reverse",
            "command-sort-reverse",
            A::ToggleSortReverse,
            &[],
        ),
        c(
            Group::View,
            "fullscreen",
            "menu-view-fullscreen",
            A::ToggleFullscreen,
            &["Enter"],
        ),
        c(
            Group::View,
            "zoom_in",
            "menu-view-zoom-in",
            A::ZoomIn,
            &["Plus", "Equals", "Semicolon"],
        ),
        c(
            Group::View,
            "zoom_out",
            "menu-view-zoom-out",
            A::ZoomOut,
            &["Minus"],
        ),
        c(
            Group::View,
            "zoom_dialog",
            "menu-view-zoom-dialog",
            A::ShowZoomDialog,
            &["Shift+Z"],
        ),
        c(
            Group::View,
            "zoom_lock",
            "menu-view-zoom-lock",
            A::ToggleZoomLock,
            &["Shift+L"],
        ),
        c(
            Group::View,
            "original_size",
            "menu-view-original-size",
            A::OriginalSize,
            &["G"],
        ),
        c(
            Group::View,
            "fit_to_window",
            "menu-view-fit-to-window",
            A::FitToWindow,
            &["F"],
        ),
        c(
            Group::View,
            "original_or_fit",
            "command-original-or-fit",
            A::ToggleOriginalFit,
            &[],
        ),
        c(
            Group::View,
            "fit_or_original",
            "command-fit-or-original",
            A::ToggleFitOriginal,
            &[],
        ),
        c(
            Group::View,
            "hover_scroll",
            "menu-view-hover-scroll",
            A::ToggleHoverScroll,
            &["Ctrl+H"],
        ),
        c(
            Group::View,
            "center_image",
            "menu-view-center-image",
            A::ToggleCenterImage,
            &[],
        ),
        c(
            Group::Window,
            "minimize",
            "menu-window-minimize",
            A::WindowMinimize,
            &["M"],
        ),
        c(
            Group::Window,
            "maximize",
            "menu-window-maximize",
            A::WindowMaximize,
            &[],
        ),
        c(
            Group::Window,
            "restore",
            "menu-window-restore",
            A::WindowRestore,
            &[],
        ),
        c(
            Group::Window,
            "always_on_top",
            "menu-window-on-top",
            A::ToggleAlwaysOnTop,
            &[],
        ),
        c(
            Group::Window,
            "caption",
            "menu-window-caption",
            A::ToggleCaption,
            &["Ctrl+Shift+C"],
        ),
        c(
            Group::Window,
            "menu_bar",
            "menu-view-menu-bar",
            A::ToggleMenuBar,
            &["Ctrl+Shift+M"],
        ),
        c(
            Group::Window,
            "toolbar",
            "menu-view-toolbar",
            A::ToggleToolbar,
            &["Ctrl+Shift+T"],
        ),
        c(
            Group::Window,
            "status_bar",
            "menu-view-status-bar",
            A::ToggleStatusBar,
            &["Ctrl+Shift+S"],
        ),
        c(
            Group::Window,
            "scroll_bars",
            "menu-view-scroll-bars",
            A::ToggleScrollBars,
            &["Ctrl+Shift+L"],
        ),
        c(
            Group::View,
            "image_info",
            "menu-image-info",
            A::ToggleInfo,
            &["I"],
        ),
        c(
            Group::View,
            "thumb_grid",
            "menu-thumb-grid",
            A::ToggleGrid,
            &["T"],
        ),
        c(
            Group::View,
            "thumb_strip",
            "menu-thumb-strip",
            A::ToggleStrip,
            &["Shift+T"],
        ),
        c(
            Group::Manga,
            "manga",
            "menu-view-manga",
            A::ToggleManga,
            &["Ctrl+G"],
        ),
        c(
            Group::Manga,
            "left_file",
            "command-left-file",
            A::LeftFile,
            &["Left"],
        ),
        c(
            Group::Manga,
            "right_file",
            "command-right-file",
            A::RightFile,
            &["Right"],
        ),
        c(
            Group::Manga,
            "one_back",
            "menu-manga-one-back",
            A::OneBack,
            &[],
        ),
        c(
            Group::Manga,
            "one_forward",
            "menu-manga-one-forward",
            A::OneForward,
            &[],
        ),
        c(
            Group::Manga,
            "right_to_left",
            "menu-manga-right-to-left",
            A::SetRightToLeft(true),
            &[],
        ),
        c(
            Group::Manga,
            "left_to_right",
            "menu-manga-left-to-right",
            A::SetRightToLeft(false),
            &[],
        ),
        c(
            Group::Manga,
            "single_landscape",
            "menu-manga-single-landscape",
            A::ToggleSingleLandscape,
            &[],
        ),
        c(
            Group::Manga,
            "single_first",
            "menu-manga-single-first",
            A::ToggleSingleFirst,
            &[],
        ),
        c(
            Group::Manga,
            "reading_left_small",
            "command-reading-left-small",
            A::ScrollReading(Left, Small),
            &[],
        ),
        c(
            Group::Manga,
            "reading_left_half",
            "command-reading-left-half",
            A::ScrollReading(Left, Half),
            &[],
        ),
        c(
            Group::Manga,
            "reading_left_end",
            "command-reading-left-end",
            A::ScrollReading(Left, End),
            &[],
        ),
        c(
            Group::Manga,
            "reading_left_wheel",
            "command-reading-left-wheel",
            A::ScrollReading(Left, Wheel),
            &[],
        ),
        c(
            Group::Manga,
            "reading_right_small",
            "command-reading-right-small",
            A::ScrollReading(Right, Small),
            &[],
        ),
        c(
            Group::Manga,
            "reading_right_half",
            "command-reading-right-half",
            A::ScrollReading(Right, Half),
            &[],
        ),
        c(
            Group::Manga,
            "reading_right_end",
            "command-reading-right-end",
            A::ScrollReading(Right, End),
            &[],
        ),
        c(
            Group::Manga,
            "reading_right_wheel",
            "command-reading-right-wheel",
            A::ScrollReading(Right, Wheel),
            &[],
        ),
        c(
            Group::Animation,
            "anim_pause",
            "menu-anim-pause",
            A::ToggleAnimPause,
            &["Slash"],
        ),
        c(
            Group::Animation,
            "anim_next_frame",
            "menu-anim-next-frame",
            A::AnimNextFrame,
            &["Period"],
        ),
        c(
            Group::Animation,
            "anim_prev_frame",
            "menu-anim-prev-frame",
            A::AnimPrevFrame,
            &["Comma"],
        ),
        c(
            Group::Other,
            "settings",
            "menu-other-settings",
            A::ShowSettings,
            &["P"],
        ),
        c(
            Group::Other,
            "key_settings",
            "menu-other-keys",
            A::ShowInput(InputTab::Keys),
            &[],
        ),
        c(
            Group::Other,
            "mouse_settings",
            "menu-other-mouse",
            A::ShowInput(InputTab::Mouse),
            &[],
        ),
        c(
            Group::Other,
            "wallpaper_center",
            "command-wallpaper-center",
            A::SetWallpaper(Placement::Center),
            &[],
        ),
        c(
            Group::Other,
            "wallpaper_tile",
            "command-wallpaper-tile",
            A::SetWallpaper(Placement::Tile),
            &[],
        ),
        c(
            Group::Other,
            "wallpaper_stretch",
            "command-wallpaper-stretch",
            A::SetWallpaper(Placement::Stretch),
            &[],
        ),
        c(
            Group::Other,
            "wallpaper_fill",
            "command-wallpaper-fill",
            A::SetWallpaper(Placement::Fill),
            &[],
        ),
        c(
            Group::Other,
            "wallpaper_fit",
            "command-wallpaper-fit",
            A::SetWallpaper(Placement::Fit),
            &[],
        ),
        c(
            Group::Other,
            "wallpaper_span",
            "command-wallpaper-span",
            A::SetWallpaper(Placement::Span),
            &[],
        ),
        c(
            Group::Other,
            "wallpaper_remove",
            "command-wallpaper-remove",
            A::RemoveWallpaper,
            &[],
        ),
        c(Group::Other, "help", "menu-help", A::ShowHelp, &["F1"]),
        c(
            Group::Other,
            "input_list",
            "menu-input-list",
            A::ShowInputList,
            &[],
        ),
        c(Group::Other, "about", "menu-other-about", A::ShowAbout, &[]),
        c(
            Group::Scroll,
            "scroll_left_small",
            "command-scroll-left-small",
            A::Scroll(Left, Small),
            &["Shift+Left"],
        ),
        c(
            Group::Scroll,
            "scroll_right_small",
            "command-scroll-right-small",
            A::Scroll(Right, Small),
            &["Shift+Right"],
        ),
        c(
            Group::Scroll,
            "scroll_up_small",
            "command-scroll-up-small",
            A::Scroll(Up, Small),
            &["Shift+Up"],
        ),
        c(
            Group::Scroll,
            "scroll_down_small",
            "command-scroll-down-small",
            A::Scroll(Down, Small),
            &["Shift+Down"],
        ),
        c(
            Group::Scroll,
            "scroll_left_half",
            "command-scroll-left-half",
            A::Scroll(Left, Half),
            &["Shift+PageUp"],
        ),
        c(
            Group::Scroll,
            "scroll_right_half",
            "command-scroll-right-half",
            A::Scroll(Right, Half),
            &["Shift+PageDown"],
        ),
        c(
            Group::Scroll,
            "scroll_up_half",
            "command-scroll-up-half",
            A::Scroll(Up, Half),
            &["PageUp"],
        ),
        c(
            Group::Scroll,
            "scroll_down_half",
            "command-scroll-down-half",
            A::Scroll(Down, Half),
            &["PageDown"],
        ),
        c(
            Group::Scroll,
            "scroll_left_end",
            "command-scroll-left-end",
            A::Scroll(Left, End),
            &["Shift+Home"],
        ),
        c(
            Group::Scroll,
            "scroll_right_end",
            "command-scroll-right-end",
            A::Scroll(Right, End),
            &["Shift+End"],
        ),
        c(
            Group::Scroll,
            "scroll_up_end",
            "command-scroll-up-end",
            A::Scroll(Up, End),
            &["Home"],
        ),
        c(
            Group::Scroll,
            "scroll_down_end",
            "command-scroll-down-end",
            A::Scroll(Down, End),
            &["End"],
        ),
        c(
            Group::Scroll,
            "scroll_left_wheel",
            "command-scroll-left-wheel",
            A::Scroll(Left, Wheel),
            &[],
        ),
        c(
            Group::Scroll,
            "scroll_right_wheel",
            "command-scroll-right-wheel",
            A::Scroll(Right, Wheel),
            &[],
        ),
        c(
            Group::Scroll,
            "scroll_up_wheel",
            "command-scroll-up-wheel",
            A::Scroll(Up, Wheel),
            &[],
        ),
        c(
            Group::Scroll,
            "scroll_down_wheel",
            "command-scroll-down-wheel",
            A::Scroll(Down, Wheel),
            &[],
        ),
        c(
            Group::Position,
            "position_top_left",
            "command-position-top-left",
            A::ScrollTo(0, 0),
            &["Num7"],
        ),
        c(
            Group::Position,
            "position_top_center",
            "command-position-top-center",
            A::ScrollTo(1, 0),
            &["Num8"],
        ),
        c(
            Group::Position,
            "position_top_right",
            "command-position-top-right",
            A::ScrollTo(2, 0),
            &["Num9"],
        ),
        c(
            Group::Position,
            "position_middle_left",
            "command-position-middle-left",
            A::ScrollTo(0, 1),
            &["Num4"],
        ),
        c(
            Group::Position,
            "position_middle_center",
            "command-position-middle-center",
            A::ScrollTo(1, 1),
            &["Num5"],
        ),
        c(
            Group::Position,
            "position_middle_right",
            "command-position-middle-right",
            A::ScrollTo(2, 1),
            &["Num6"],
        ),
        c(
            Group::Position,
            "position_bottom_left",
            "command-position-bottom-left",
            A::ScrollTo(0, 2),
            &["Num1"],
        ),
        c(
            Group::Position,
            "position_bottom_center",
            "command-position-bottom-center",
            A::ScrollTo(1, 2),
            &["Num2"],
        ),
        c(
            Group::Position,
            "position_bottom_right",
            "command-position-bottom-right",
            A::ScrollTo(2, 2),
            &["Num3"],
        ),
        c(
            Group::Popup,
            "popup_root",
            "menu-root",
            A::Popup(Menu::Root),
            &["Menu", "Shift+F10"],
        ),
        c(
            Group::Popup,
            "popup_file",
            "menu-file",
            A::Popup(Menu::File),
            &[],
        ),
        c(
            Group::Popup,
            "popup_edit",
            "menu-edit",
            A::Popup(Menu::Edit),
            &[],
        ),
        c(
            Group::Popup,
            "popup_image",
            "menu-image",
            A::Popup(Menu::Image),
            &[],
        ),
        c(
            Group::Popup,
            "popup_new_window",
            "menu-new-window",
            A::Popup(Menu::NewWindow),
            &[],
        ),
        c(
            Group::Popup,
            "popup_open_with",
            "menu-open-with",
            A::Popup(Menu::OpenWith),
            &["X"],
        ),
        c(
            Group::Popup,
            "popup_copy_name",
            "menu-copy-name",
            A::Popup(Menu::CopyName),
            &[],
        ),
        c(
            Group::Popup,
            "popup_view",
            "menu-view",
            A::Popup(Menu::View),
            &[],
        ),
        c(
            Group::Popup,
            "popup_list",
            "menu-list",
            A::Popup(Menu::List),
            &[],
        ),
        c(
            Group::Popup,
            "popup_other",
            "menu-other",
            A::Popup(Menu::Other),
            &[],
        ),
        c(
            Group::Popup,
            "popup_history",
            "menu-file-history",
            A::Popup(Menu::History),
            &[],
        ),
        c(
            Group::Popup,
            "popup_bookmarks",
            "menu-bookmarks",
            A::Popup(Menu::Bookmarks),
            &[],
        ),
        c(
            Group::Popup,
            "popup_display_option",
            "menu-view-display-option",
            A::Popup(Menu::DisplayOption),
            &["Y"],
        ),
        c(
            Group::Popup,
            "popup_fit_option",
            "menu-view-fit-option",
            A::Popup(Menu::FitOption),
            &[],
        ),
        c(
            Group::Popup,
            "popup_rotate_option",
            "menu-view-rotate-option",
            A::Popup(Menu::RotateOption),
            &[],
        ),
        c(
            Group::Popup,
            "popup_manga",
            "menu-view-manga",
            A::Popup(Menu::Manga),
            &[],
        ),
        c(
            Group::Popup,
            "popup_thumbnails",
            "menu-thumbnails",
            A::Popup(Menu::Thumbnails),
            &[],
        ),
        c(
            Group::Popup,
            "popup_method",
            "menu-method",
            A::Popup(Menu::Method),
            &[],
        ),
        c(
            Group::Popup,
            "popup_animation",
            "menu-view-animation",
            A::Popup(Menu::Animation),
            &[],
        ),
        c(
            Group::Popup,
            "popup_toolbar_option",
            "menu-view-toolbar-options",
            A::Popup(Menu::ToolbarOption),
            &[],
        ),
        c(
            Group::Popup,
            "popup_window",
            "menu-window",
            A::Popup(Menu::Window),
            &[],
        ),
        c(
            Group::Popup,
            "popup_sort",
            "menu-sort",
            A::Popup(Menu::Sort),
            &[],
        ),
        c(
            Group::Popup,
            "popup_wallpaper",
            "menu-wallpaper",
            A::Popup(Menu::Wallpaper),
            &["W"],
        ),
        c(
            Group::Popup,
            "popup_theme",
            "menu-other-theme",
            A::Popup(Menu::Theme),
            &[],
        ),
        c(
            Group::Popup,
            "popup_language",
            "menu-other-language",
            A::Popup(Menu::Language),
            &[],
        ),
    ]
};

pub fn by_id(id: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{I18n, Language};

    #[test]
    fn every_command_has_a_name() {
        let i18n = I18n::new(Language::Ja);
        let labels = COMMANDS.iter().map(|c| c.label);
        for label in labels.chain(Group::ALL.map(Group::label)) {
            assert_ne!(i18n.tr(label), label);
        }
    }
}
