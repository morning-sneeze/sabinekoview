//! 中央に出す、大きさの変わらないダイアログ。説明の要るものには、題名の右に「？」を付ける。

use egui::{Align2, Atom, Context, FontId, IdSalt, Sense, TextStyle, Ui, UiBuilder, Vec2};
use egui::{Rect, Response, Role, WidgetInfo, vec2};

use crate::help::Topic;
use crate::i18n::I18n;

/// 画像の横に出すダイアログの、端からの間（論理ピクセル）。
const BESIDE_MARGIN: f32 = 16.0;

/// ダイアログの下に並べるボタンの、最小の大きさと、文字の左右の余白。
const BUTTON_SIZE: Vec2 = vec2(84.0, 24.0);
const BUTTON_PAD: f32 = 8.0;

/// ダイアログの下に並べるボタン。`key` は、同じことをする決まったキー（無ければ空）。
pub fn button(ui: &mut Ui, enabled: bool, text: &str, key: &str) -> Response {
    let mut button = egui::Button::new(text).min_size(BUTTON_SIZE);
    if !key.is_empty() {
        button = button.shortcut_text(key);
    }
    ui.scope(|ui| {
        let padding = &mut ui.spacing_mut().button_padding.x;
        *padding = padding.max(BUTTON_PAD);
        ui.add_enabled(enabled, button)
    })
    .inner
}

/// ダイアログの下に並べるボタンの行。並びはそのままで、中身の右端に寄せる。
pub fn footer<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    footer_with_left(ui, |_| (), add).1
}

/// [`footer`] と同じ行の左端に、ダイアログの全体に効くボタン（`left`）も置く。
pub fn footer_with_left<L, R>(
    ui: &mut Ui,
    left: impl FnOnce(&mut Ui) -> L,
    add: impl FnOnce(&mut Ui) -> R,
) -> (L, R) {
    let right = ui.min_rect().right();
    ui.horizontal(|ui| (left(ui), align_right(ui, right, add)))
        .inner
}

/// 横に並べる行の残りを、`right` に右端がそろうように置く。幅は並べてみるまで分からないので、
/// 前に描いたときの幅を使い、違っていたらその場で描き直す。右から順に置くと、Tab で移る順が逆になる。
pub fn align_right<R>(ui: &mut Ui, right: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.scope_id().with("align-right");
    let known: Option<f32> = ui.data(|d| d.get_temp(id));
    if let Some(width) = known {
        ui.add_space((right - ui.cursor().left() - width).max(0.0));
    }
    let left = ui.cursor().left();
    let inner = add(ui);
    let width = ui.min_rect().right() - left;
    if known.is_none_or(|known| (known - width).abs() > 0.1) {
        ui.data_mut(|d| d.insert_temp(id, width));
        ui.ctx().request_discard("dialog footer");
    }
    inner
}

/// 下のボタンの上の線。ボタンの上のすき間が、下のふちまでの余白 `bottom` と同じになるようにする。
pub fn footer_line(ui: &mut Ui, bottom: f32) {
    let line = ui.visuals().widgets.noninteractive.bg_stroke.width;
    let height = ui.separator().rect.height();
    let below = (height - line) / 2.0 + ui.spacing().item_spacing.y;
    ui.add_space((bottom - below).max(0.0));
}

/// ダイアログを出す。× で閉じたら false。`help` があれば「？」を付け、押されたら `take_help` で渡す。
pub fn show(
    ctx: &Context,
    i18n: &I18n,
    title: String,
    help: Option<Topic>,
    add: impl FnOnce(&mut Ui),
) -> bool {
    show_at(ctx, i18n, title, help, None, crate::app::dialog_body(add))
}

/// 左に一覧のあるダイアログ（[`crate::settings_dialog::tabbed`]）を出す。
/// 右側の文字のまわりは `tabbed` が空ける。
pub fn show_tabbed(
    ctx: &Context,
    i18n: &I18n,
    title: String,
    help: Topic,
    add: impl FnOnce(&mut Ui),
) -> bool {
    let add = crate::app::tabbed_body(add);
    show_at(ctx, i18n, title, Some(help), None, add)
}

/// 画像を見ながら使うダイアログを、`area` の右上に出す。題名をつかんで動かせる。
pub fn show_beside(
    ctx: &Context,
    i18n: &I18n,
    title: String,
    help: Topic,
    area: Rect,
    add: impl FnOnce(&mut Ui),
) -> bool {
    let add = crate::app::dialog_body(add);
    show_at(ctx, i18n, title, Some(help), Some(area), add)
}

fn show_at(
    ctx: &Context,
    i18n: &I18n,
    title: String,
    help: Option<Topic>,
    beside: Option<Rect>,
    add: impl FnOnce(&mut Ui),
) -> bool {
    let style = ctx.global_style();
    let frame = crate::app::dialog_frame(ctx);
    // egui が × のために空ける大きさ。
    let heading = ctx.fonts_mut(|f| f.row_height(&TextStyle::Heading.resolve(&style)));
    let button = heading.max(style.spacing.icon_width);
    let title_id = title.clone();
    let mut atoms = egui::Atoms::new(title);
    if help.is_some() {
        // 題名が「？」に重ならないよう、その分の場所を空ける。
        let space = Vec2::splat(button);
        atoms.push_right(Atom::custom(IdSalt::new("help-button"), space));
    }
    let mut open = true;
    let id = beside.map(|_| egui::Id::unique(("beside", &title_id)));
    let window = egui::Window::new(atoms)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .auto_sized()
        .frame(frame);
    let window = match (beside, id) {
        (Some(area), Some(id)) => window
            .id(id)
            .pivot(Align2::RIGHT_TOP)
            .default_pos(area.right_top() + vec2(-BESIDE_MARGIN, BESIDE_MARGIN)),
        _ => window.anchor(Align2::CENTER_CENTER, Vec2::ZERO),
    };
    let shown = window.show(ctx, add);
    if let (Some(topic), Some(shown)) = (help, shown) {
        let window = shown.response;
        let right = frame.stroke.width + f32::from(frame.inner_margin.right);
        let top = frame.stroke.width + f32::from(frame.inner_margin.top);
        let gap = button + style.spacing.item_spacing.x;
        let corner = window.rect.right_top();
        let center = corner + vec2(-right - button / 2.0 - gap, top + button / 2.0);
        let rect = Rect::from_center_size(center, Vec2::splat(button));
        let id = window.id.with("help-button");
        let builder = UiBuilder::new().layer_id(window.layer_id).max_rect(rect);
        help_button(&Ui::new(ctx.clone(), id, builder), i18n, rect, topic);
    }
    open
}

fn help_button(ui: &Ui, i18n: &I18n, rect: Rect, topic: Topic) {
    let response = ui.interact(rect, ui.scope_id().with("button"), Sense::click());
    let label = i18n.tr("menu-help");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let visuals = ui.style().interact(&response);
    let color = visuals.fg_stroke.color;
    let radius = ui.spacing().icon_width / 2.0;
    ui.painter()
        .circle_stroke(rect.center(), radius, (1.0, color));
    let font = FontId::proportional(radius * 1.7);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, "?", font, color);
    if response.on_hover_text(label).clicked() {
        ui.data_mut(|d| d.insert_temp(request_id(), Some(topic)));
    }
}

fn request_id() -> egui::Id {
    egui::Id::unique("help-request")
}

/// 「？」が押されていれば、開くヘルプの箇所。
pub fn take_help(ctx: &Context) -> Option<Topic> {
    ctx.data_mut(|d| d.remove_temp::<Option<Topic>>(request_id()))
        .flatten()
}
