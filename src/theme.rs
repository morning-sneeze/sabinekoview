//! 配色。画面で使う色は、すべてここの表から取る。
//!
//! 見やすさの目安は WCAG 2.2 の AA：文字と地の明るさの差は 4.5 以上、枠や印は 3 以上。
//! 下のテストで、色覚の違いを再現したときも含めて確かめる。

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use egui::{
    Color32, Context, CornerRadius, Frame, Margin, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, Ui, Vec2, Visuals, pos2, vec2,
};
use serde::{Deserialize, Serialize};

/// 配色の選び方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeSetting {
    /// OS が明るい設定ならライト、暗い設定ならダーク。
    Os,
    Light,
    #[default]
    Dark,
    SabiNeko,
}

impl ThemeSetting {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Os, "theme-os"),
        (Self::Light, "theme-light"),
        (Self::Dark, "theme-dark"),
        (Self::SabiNeko, "theme-sabineko"),
    ];

    /// OS に尋ねずに決まる配色。
    fn fixed(self) -> Option<Theme> {
        match self {
            Self::Os => None,
            Self::Light => Some(Theme::Light),
            Self::Dark => Some(Theme::Dark),
            Self::SabiNeko => Some(Theme::SabiNeko),
        }
    }
}

/// 実際に使う配色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
    SabiNeko,
}

/// 役割ごとの色。
#[derive(Debug)]
pub struct Palette {
    pub dark: bool,
    /// 画像のまわり。画像の色が違って見えないよう、灰色に近い色にする。
    pub canvas: Color32,
    /// 画像のまわりに置く文字。
    pub canvas_text: Color32,
    /// メニューバー、ツールバー、ステータスバー。
    pub panel: Color32,
    /// ダイアログとメニュー。
    window: Color32,
    window_line: Color32,
    /// ダイアログの題名の帯。
    title: Color32,
    /// 入力欄とグラフの地。
    field: Color32,
    stripe: Color32,
    pub text: Color32,
    text_weak: Color32,
    /// メニューの右に添えるキー。選んだ色の上でも読めるようにする。
    text_key: Color32,
    text_button: Color32,
    text_strong: Color32,
    /// 区切り線。
    line: Color32,
    /// ボタンやチェックの枠。
    border: Color32,
    button: Color32,
    hover: Color32,
    press: Color32,
    /// 選んだ所の地と、その上の文字。
    select: Color32,
    select_text: Color32,
    /// 選んだ所に添える印や枠。
    pub accent: Color32,
    link: Color32,
    pub warn: Color32,
    /// ヒストグラムの山（全体、赤、緑、青）。
    pub graph: Color32,
    pub channels: [Color32; 3],
    /// ボタンの角の丸み。
    radius: u8,
    /// ダイアログとメニューの角の丸み。
    window_radius: u8,
    menu_radius: u8,
    /// ボタンやメニューの行の、文字の左右の余白。角が丸いほど広くする。
    pad: i8,
    /// 猫の絵と肉球の印を出す。
    pub cat: bool,
}

const fn gray(v: u8) -> Color32 {
    Color32::from_gray(v)
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

static DARK: Palette = Palette {
    dark: true,
    canvas: gray(24),
    canvas_text: gray(170),
    panel: gray(32),
    window: gray(37),
    window_line: gray(84),
    title: gray(46),
    field: gray(20),
    stripe: gray(43),
    text: gray(208),
    text_weak: gray(174),
    text_key: gray(202),
    text_button: gray(228),
    text_strong: gray(255),
    line: gray(66),
    border: gray(124),
    button: gray(52),
    hover: gray(66),
    press: gray(46),
    select: rgb(0x0a5278),
    select_text: gray(255),
    accent: rgb(0x5cb8ec),
    link: rgb(0x7cc4f5),
    warn: rgb(0xfacd62),
    graph: gray(180),
    channels: [rgb(0xff7a6b), rgb(0x4fc08a), rgb(0x7aa7ff)],
    radius: 3,
    window_radius: 4,
    menu_radius: 3,
    pad: 4,
    cat: false,
};

static LIGHT: Palette = Palette {
    dark: false,
    canvas: gray(226),
    canvas_text: gray(82),
    panel: gray(243),
    window: gray(250),
    window_line: gray(170),
    title: gray(236),
    field: gray(255),
    stripe: gray(240),
    text: gray(48),
    text_weak: gray(98),
    text_key: gray(88),
    text_button: gray(32),
    text_strong: gray(0),
    line: gray(208),
    border: gray(134),
    button: gray(236),
    hover: gray(222),
    press: gray(212),
    select: rgb(0xbfe0f5),
    select_text: rgb(0x00324d),
    accent: rgb(0x0a6aa1),
    link: rgb(0x0a62a0),
    warn: rgb(0x7c4900),
    graph: gray(96),
    channels: [rgb(0xc8321f), rgb(0x12804a), rgb(0x2f62d0)],
    radius: 3,
    window_radius: 4,
    menu_radius: 3,
    pad: 4,
    cat: false,
};

/// アイコンのサビ猫の色：毛の黒と茶、目の黄緑、生成りの白。
static SABINEKO: Palette = Palette {
    dark: true,
    canvas: rgb(0x1b1a1a),
    canvas_text: rgb(0xb3aeab),
    panel: rgb(0x262122),
    window: rgb(0x2b2527),
    window_line: rgb(0x6a5c57),
    title: rgb(0x372d2e),
    field: rgb(0x171213),
    stripe: rgb(0x332c2d),
    text: rgb(0xddd3cb),
    text_weak: rgb(0xbfb2aa),
    text_key: rgb(0xcfc3ba),
    text_button: rgb(0xf3e9e0),
    text_strong: rgb(0xfff8ef),
    line: rgb(0x4a4041),
    border: rgb(0x927f76),
    button: rgb(0x3b3233),
    hover: rgb(0x4d4140),
    press: rgb(0x352c2d),
    select: rgb(0x704329),
    select_text: rgb(0xfff8ef),
    accent: rgb(0xd3db62),
    link: rgb(0x9cc8ec),
    warn: rgb(0xf8b955),
    graph: rgb(0xbdb2aa),
    channels: [rgb(0xf58a78), rgb(0x5fc48f), rgb(0x86b4f4)],
    radius: 11,
    window_radius: 17,
    menu_radius: 13,
    pad: 9,
    cat: true,
};

impl Theme {
    const ALL: [Theme; 3] = [Theme::Dark, Theme::Light, Theme::SabiNeko];

    pub fn palette(self) -> &'static Palette {
        match self {
            Theme::Dark => &DARK,
            Theme::Light => &LIGHT,
            Theme::SabiNeko => &SABINEKO,
        }
    }
}

/// 今の配色（`Theme::ALL` の番号）。仮の表示など、画面とは別のスレッドからも読む。
static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Theme {
    Theme::ALL[usize::from(CURRENT.load(Ordering::Relaxed))]
}

/// 今の配色の色。
pub fn palette() -> &'static Palette {
    current().palette()
}

fn set_current(theme: Theme) {
    CURRENT.store(theme as u8, Ordering::Relaxed);
}

impl Palette {
    pub fn visuals(&self) -> Visuals {
        let mut v = match self.dark {
            true => Visuals::dark(),
            false => Visuals::light(),
        };
        let thin = |color| Stroke::new(1.0, color);
        v.panel_fill = self.panel;
        v.window_fill = self.window;
        v.window_stroke = thin(self.window_line);
        v.window_corner_radius = CornerRadius::same(self.window_radius);
        v.menu_corner_radius = CornerRadius::same(self.menu_radius);
        v.extreme_bg_color = self.field;
        v.faint_bg_color = self.stripe;
        v.weak_text_color = Some(self.text_weak);
        v.hyperlink_color = self.link;
        v.warn_fg_color = self.warn;
        v.error_fg_color = self.channels[0];
        v.selection.bg_fill = self.select;
        v.selection.stroke = thin(self.select_text);
        v.text_cursor.stroke.color = self.accent;
        // 使えない項目の薄さ。
        v.disabled_alpha = if self.dark { 0.5 } else { 0.55 };

        let w = &mut v.widgets;
        // 地、枠、文字。枠の太さは変えず、文字の太さは egui の決めたものを使う。
        for (widget, fill, frame, text) in [
            (&mut w.noninteractive, self.window, self.line, self.text),
            (&mut w.inactive, self.button, self.border, self.text_button),
            (&mut w.hovered, self.hover, self.accent, self.text_strong),
            (&mut w.active, self.press, self.accent, self.text_strong),
            (&mut w.open, self.press, self.border, self.text_strong),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = thin(frame);
            widget.fg_stroke.color = text;
            widget.corner_radius = CornerRadius::same(self.radius);
        }
        // egui は、開いているボタンの地を、ダイアログの題名の帯にも使う。
        w.open.weak_bg_fill = self.title;
        v
    }
}

/// OS の明暗を調べている途中の答え。
type Answer = std::sync::mpsc::Receiver<Option<bool>>;

/// 設定と OS に合わせて、配色を決める係。
pub struct Follower {
    setting: ThemeSetting,
    /// OS に尋ねている途中（Linux）。
    asking: Option<Answer>,
    /// 最後に egui から知らされた、OS の明暗。
    system: Option<egui::Theme>,
    /// タイトルバーを塗ったときの、ウィンドウと配色。
    #[cfg(windows)]
    title_bar: Option<(isize, Theme)>,
}

impl Follower {
    /// 起動してすぐに呼ぶ。Windows では、ここで配色が決まる。
    pub fn start(setting: ThemeSetting) -> Self {
        let mut follower = Self {
            setting,
            asking: None,
            system: None,
            #[cfg(windows)]
            title_bar: None,
        };
        follower.decide();
        follower
    }

    fn decide(&mut self) {
        self.asking = None;
        match self.setting.fixed() {
            Some(theme) => set_current(theme),
            #[cfg(windows)]
            None => self.answered(os_is_dark()),
            // 返事を待つことがあるので、裏で尋ねる。
            #[cfg(not(windows))]
            None => {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || tx.send(os_is_dark()));
                self.asking = Some(rx);
            }
        }
    }

    /// 答えが無いときは、ダークにする。
    fn answered(&self, dark: Option<bool>) {
        set_current(match dark {
            Some(false) => Theme::Light,
            _ => Theme::Dark,
        });
    }

    /// 最初の画面を描く前に呼ぶ。OS の答えを少しだけ待つ（あとで変わると、ちらつくため）。
    pub fn begin(&mut self, ctx: &Context) {
        const WAIT: Duration = Duration::from_millis(200);
        if let Some(rx) = &self.asking
            && let Ok(dark) = rx.recv_timeout(WAIT)
        {
            self.asking = None;
            self.answered(dark);
        }
        self.show(ctx);
    }

    /// 設定を変えたとき。
    pub fn set(&mut self, ctx: &Context, setting: ThemeSetting) {
        self.setting = setting;
        self.decide();
        self.show(ctx);
    }

    /// OS の明暗が変わったら合わせる。変わったことを知らせない OS もあるので、
    /// ウィンドウが手前に来たときにも尋ねる。
    pub fn follow(&mut self, ctx: &Context) {
        if self.setting != ThemeSetting::Os {
            return;
        }
        let (system, focused) = ctx.input(|i| {
            let focused = i.events.contains(&egui::Event::WindowFocused(true));
            (i.raw.system_theme, focused)
        });
        let before = current();
        if self.asking.is_none() && (focused || system != self.system) {
            self.decide();
        }
        self.system = system;
        if let Some(rx) = &self.asking {
            use std::sync::mpsc::TryRecvError;
            match rx.try_recv() {
                Ok(dark) => {
                    self.asking = None;
                    self.answered(dark);
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
                Err(TryRecvError::Disconnected) => self.asking = None,
            }
        }
        if current() != before {
            self.show(ctx);
        }
    }

    /// 今の配色を画面に反映する。
    fn show(&self, ctx: &Context) {
        let palette = palette();
        let (theme, system) = match palette.dark {
            true => (egui::Theme::Dark, egui::SystemTheme::Dark),
            false => (egui::Theme::Light, egui::SystemTheme::Light),
        };
        ctx.set_visuals_of(theme, palette.visuals());
        ctx.style_mut_of(theme, |s| {
            s.spacing.button_padding.x = f32::from(palette.pad);
            // 初めの大きさ（9）は、漢字には小さすぎる。
            let small = egui::FontId::proportional(SMALL_TEXT);
            s.text_styles.insert(egui::TextStyle::Small, small);
        });
        ctx.set_theme(theme);
        // Windows では、任せないと、OS の明暗が変わったときに知らせが来ない。
        let system = match self.setting {
            ThemeSetting::Os if cfg!(windows) => egui::SystemTheme::SystemDefault,
            _ => system,
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(system));
        #[cfg(windows)]
        crate::dark_menu::set(palette.dark);
        ctx.request_repaint();
    }

    /// タイトルバーを、メニューバーと同じ色にする（Windows 11）。`owner` は本番のウィンドウ。
    #[cfg(windows)]
    pub fn paint_title_bar(&mut self, owner: isize) {
        let wanted = Some((owner, current()));
        if owner != 0 && self.title_bar != wanted {
            self.title_bar = wanted;
            crate::first_paint::paint_title_bar(owner);
        }
    }
}

/// Windows の「アプリの色」。設定が無ければ、ライト。
#[cfg(windows)]
fn os_is_dark() -> Option<bool> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;
    let (mut light, mut size) = (1u32, size_of::<u32>() as u32);
    // SAFETY: 書き込み先は u32 で、その大きさを渡している。
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        )
    };
    Some(result == ERROR_SUCCESS && light == 0)
}

/// デスクトップの設定。決まっていないか、尋ねられなければ None。
#[cfg(not(windows))]
fn os_is_dark() -> Option<bool> {
    crate::portal::prefers_dark()
}

/// 注意の印（三角と「!」）。色だけに頼らないように添える。文字にすると、フォントによっては出ない。
pub fn warn_mark(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let r = size / 2.0;
    let at = |x: f32, y: f32| center + vec2(x * r, y * r);
    let corners = vec![at(0.0, -0.8), at(0.95, 0.8), at(-0.95, 0.8)];
    let line = Stroke::new((size * 0.09).max(1.0), color);
    painter.add(Shape::closed_line(corners, line));
    painter.line_segment([at(0.0, -0.25), at(0.0, 0.25)], line);
    painter.circle_filled(at(0.0, 0.53), line.width * 0.7, color);
}

/// 注意の文。前に印を付ける。
pub fn warn_label(ui: &mut Ui, text: impl Into<String>) -> Response {
    let color = palette().warn;
    let text = egui::RichText::new(text).color(color);
    let add = |ui: &mut Ui| {
        let size = ui.text_style_height(&egui::TextStyle::Body);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        warn_mark(ui.painter(), rect.center(), size * 0.85, color);
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(text)
    };
    match ui.layout().is_horizontal() {
        true => ui.scope(add).inner,
        false => ui.horizontal_wrapped(add).inner,
    }
}

/// 色を選ぶボタン。
pub fn color_button(ui: &mut Ui, color: &mut [u8; 3]) -> Response {
    let response = ui.color_edit_button_srgb(color);
    frame_color(ui, &response);
    response
}

/// 色を選ぶボタンに枠を付ける。地と同じような色でも、ボタンの場所が分かるように。
pub fn frame_color(ui: &Ui, button: &Response) {
    let visuals = ui.style().interact(button);
    let rect = button.rect.expand(visuals.expansion);
    let kind = egui::StrokeKind::Inside;
    ui.painter()
        .rect_stroke(rect, visuals.corner_radius, visuals.bg_stroke, kind);
}

/// メニューの中身を描く前に呼ぶ。カーソルを重ねた項目と、開いている項目を、選んだ色にする。
pub fn menu_colors(ui: &mut Ui) {
    let palette = palette();
    ui.spacing_mut().button_padding.x = f32::from(palette.pad);
    let visuals = ui.visuals_mut();
    visuals.weak_text_color = Some(palette.text_key);
    let w = &mut visuals.widgets;
    for widget in [&mut w.hovered, &mut w.active, &mut w.open] {
        widget.bg_fill = palette.select;
        widget.weak_bg_fill = palette.select;
        widget.fg_stroke.color = palette.select_text;
    }
}

/// メニューバーを描く前に呼ぶ。名前の間隔は変えずに、色の付く幅だけを広げる。
pub fn menu_bar_colors(ui: &mut Ui) {
    menu_colors(ui);
    let spacing = ui.spacing_mut();
    spacing.button_padding.x = 6.0;
    spacing.item_spacing.x = 0.0;
}

/// メニューの中のチェックや丸。ほかの項目と同じように、行の全体で押せて、重ねると色が付く。
/// egui のメニューは枠をすべて消すので、枠も付け直す。
pub fn menu_choice(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> Response) -> Response {
    let palette = palette();
    ui.scope(|ui| {
        let id = ui.next_auto_id().with("row");
        let row = ui.painter().add(Shape::Noop);
        // カーソルは行が受け取るので、箱の見た目は、前の回に重なっていたかで決める。
        let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_stroke = Stroke::new(1.0, palette.border);
        w.hovered.bg_stroke = Stroke::new(1.0, palette.select_text);
        w.active.bg_stroke = w.hovered.bg_stroke;
        let (radius, expansion) = (w.hovered.corner_radius, w.hovered.expansion);
        if hovered {
            w.inactive = w.hovered;
        }
        let margin = Margin::symmetric(palette.pad, 0);
        let inner = Frame::new().inner_margin(margin).show(ui, add);
        let rect = inner.response.rect;
        // キーボードでは、中のチェックや丸を選ぶ。
        let whole = ui.interact(rect, id, Sense::CLICK);
        if whole.hovered() || inner.inner.has_focus() {
            let fill = Shape::rect_filled(rect.expand(expansion), radius, palette.select);
            ui.painter().set(row, fill);
        }
        whole | inner.inner
    })
    .inner
}

/// 選んだ項目の印：左の縦線か、右の端の肉球。
pub fn mark_selected(painter: &Painter, rect: Rect) {
    let palette = palette();
    if palette.cat {
        paw(
            painter,
            pos2(rect.right() - 13.0, rect.center().y + 2.0),
            palette.accent,
        );
    } else {
        let size = vec2(3.0, rect.height() - 8.0);
        let bar = Rect::from_min_size(rect.min + vec2(0.0, 4.0), size);
        painter.rect_filled(bar, 1.0, palette.accent);
    }
}

fn paw(painter: &Painter, center: Pos2, color: Color32) {
    // 手のひらは丸を3つ重ね、指は4つ並べる。
    for (x, y, r) in [
        (0.0, 0.6, 3.0),
        (-1.9, 2.0, 2.0),
        (1.9, 2.0, 2.0),
        (-5.0, -1.8, 1.6),
        (-1.9, -5.0, 1.6),
        (1.9, -5.0, 1.6),
        (5.0, -1.8, 1.6),
    ] {
        painter.circle_filled(center + vec2(x, y), r, color);
    }
}

/// 補足などの、小さい文字の大きさ。
const SMALL_TEXT: f32 = 11.0;

/// 猫の絵の、幅÷高さ。
const CAT_ASPECT: f32 = 226.0 / 210.0;
/// 猫の高さの上限と、これより低い領域では出さない高さ（論理ピクセル）。
const CAT_HEIGHT: f32 = 175.0;
const CAT_MIN_AREA: f32 = 280.0;

/// 画像がないときに、`area` の下のふちから顔を出す猫。
pub fn draw_cat(painter: &Painter, area: Rect) {
    if !palette().cat || area.height() < CAT_MIN_AREA {
        return;
    }
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    // 画面の画素にそろえて、ぼやけないようにする。
    let height = ((area.height() * 0.33).min(CAT_HEIGHT) * ppp).round() as u32;
    let id = egui::Id::unique("empty-view-cat");
    let kept = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id));
    let kept = kept.filter(|t| t.resolution()[1] == height as usize);
    let texture = kept.or_else(|| {
        let texture = ctx.load_texture("cat", cat_image(height)?, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
        Some(texture)
    });
    let Some(texture) = texture else { return };
    let size = texture.resolution_vec2() / ppp;
    let left = ((area.center().x - size.x / 2.0) * ppp).round() / ppp;
    let rect = Rect::from_min_size(pos2(left, area.bottom() - size.y), size);
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(texture.id(), rect, whole, Color32::WHITE);
}

fn cat_image(height: u32) -> Option<egui::ColorImage> {
    use resvg::{tiny_skia, usvg};
    let svg = include_str!("../assets/cat.svg");
    let tree =
        usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let width = (height as f32 * CAT_ASPECT).round() as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    let scale = height as f32 / tree.size().height();
    let transform = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let size = [width as usize, height as usize];
    Some(egui::ColorImage::from_rgba_premultiplied(
        size,
        pixmap.data(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Linear = [f64; 3];

    fn linear(c: Color32) -> Linear {
        [c.r(), c.g(), c.b()].map(|v| {
            let v = f64::from(v) / 255.0;
            match v <= 0.04045 {
                true => v / 12.92,
                false => ((v + 0.055) / 1.055).powf(2.4),
            }
        })
    }

    /// WCAG の、明るさの差（1〜21）。
    fn contrast(a: Linear, b: Linear) -> f64 {
        let luminance = |[r, g, b]: Linear| 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// 色覚の違いの再現（Machado ほか 2009、程度 1.0）：1型、2型、3型。
    const VISIONS: [[[f64; 3]; 3]; 3] = [
        [
            [0.152286, 1.052583, -0.204868],
            [0.114503, 0.786281, 0.099216],
            [-0.003882, -0.048116, 1.051998],
        ],
        [
            [0.367322, 0.860646, -0.227968],
            [0.280085, 0.672501, 0.047413],
            [-0.011820, 0.042940, 0.968881],
        ],
        [
            [1.255528, -0.076749, -0.178779],
            [-0.078411, 0.930809, 0.147602],
            [0.004733, 0.691367, 0.303900],
        ],
    ];

    fn seen(vision: &[[f64; 3]; 3], c: Linear) -> Linear {
        vision.map(|row| {
            let v: f64 = row.iter().zip(c).map(|(a, b)| a * b).sum();
            v.clamp(0.0, 1.0)
        })
    }

    #[test]
    fn colors_are_easy_to_tell_apart() {
        const TEXT: f64 = 4.5;
        const SHAPE: f64 = 3.0;
        for theme in Theme::ALL {
            let p = theme.palette();
            let [red, green, blue] = p.channels;
            let pairs = [
                ("文字", p.text, p.window, TEXT),
                ("帯の文字", p.text, p.panel, TEXT),
                ("題名", p.text, p.title, TEXT),
                ("画像のまわりの文字", p.canvas_text, p.canvas, TEXT),
                ("画像のまわりのファイル名", p.text, p.canvas, TEXT),
                ("ボタンの文字", p.text_button, p.button, TEXT),
                ("メニューの文字", p.text_button, p.window, TEXT),
                ("重ねたボタンの文字", p.text_strong, p.hover, TEXT),
                ("入力欄の文字", p.text_button, p.field, TEXT),
                ("薄い文字", p.text_weak, p.window, TEXT),
                ("帯の薄い文字", p.text_weak, p.panel, TEXT),
                ("メニューのキー", p.text_key, p.window, TEXT),
                ("選んだ所のキー", p.text_key, p.select, TEXT),
                ("ボタンの薄い文字", p.text_weak, p.button, TEXT),
                ("重ねたボタンの薄い文字", p.text_weak, p.hover, TEXT),
                ("選んだ所の文字", p.select_text, p.select, TEXT),
                ("選んだ所の強い文字", p.text_strong, p.select, TEXT),
                ("注意", p.warn, p.window, TEXT),
                ("帯の注意", p.warn, p.panel, TEXT),
                ("選んだ所の注意", p.warn, p.select, TEXT),
                ("重ねた所の注意", p.warn, p.hover, TEXT),
                ("リンク", p.link, p.window, TEXT),
                ("枠", p.border, p.window, SHAPE),
                ("帯の枠", p.border, p.panel, SHAPE),
                ("印", p.accent, p.window, SHAPE),
                ("帯の印", p.accent, p.panel, SHAPE),
                ("選んだ所の印", p.accent, p.select, SHAPE),
                ("選んだ見本の枠", p.accent, p.canvas, SHAPE),
                ("グラフ", p.graph, p.field, SHAPE),
                ("赤のグラフ", red, p.field, SHAPE),
                ("緑のグラフ", green, p.field, SHAPE),
                ("青のグラフ", blue, p.field, SHAPE),
            ];
            for (name, a, b, wanted) in pairs {
                let (a, b) = (linear(a), linear(b));
                let all = VISIONS.iter().map(|v| contrast(seen(v, a), seen(v, b)));
                let worst = all.fold(contrast(a, b), f64::min);
                assert!(worst >= wanted, "{theme:?} {name}: {worst:.2} < {wanted}");
            }
        }
    }

    #[test]
    fn canvas_is_nearly_gray() {
        for theme in Theme::ALL {
            let c = theme.palette().canvas;
            let channels = [c.r(), c.g(), c.b()];
            let (min, max) = (channels.iter().min(), channels.iter().max());
            assert!(max.unwrap() - min.unwrap() <= 3, "{theme:?}");
        }
    }

    #[test]
    fn theme_numbers_match() {
        for (i, theme) in Theme::ALL.into_iter().enumerate() {
            assert_eq!(theme as usize, i);
        }
    }

    #[test]
    fn cat_is_drawn() {
        let image = cat_image(210).unwrap();
        assert_eq!(image.resolution(), [226, 210]);
        assert_eq!(image[(0, 0)], Color32::TRANSPARENT);
        // 茶色の側の額。
        assert_eq!(image[(140, 70)], rgb(0x8c5736));
    }
}
