//! 画像全体や範囲を加工するダイアログ（シート No.60〜No.72）。色の調整などは、画像を見ながら決められるように、
//! 加工した画像のうち画面に出す分だけを別のスレッドで作って、元の画像の代わりに描く。画像全体の加工は、
//! OK を押したときに行う。

use super::edit::Step;
use super::*;
use crate::adjust::{self, Adjust, Histogram, Ready};
use crate::adjust_dialogs::{AdjustDialog, Compare, Kind};
use crate::color::ToSrgb;
use crate::edit::{Document, Op, State};
use crate::edit_dialogs::Outcome;
use crate::print;
use crate::resample::{self, Method, Params, Region};
use crate::scaler;
use crate::select::Area;
use crate::size_dialogs::{CanvasDialog, ResizeDialog, RotateDialog};
use image::RgbaImage;

#[derive(Default)]
pub struct Adjusting {
    dialog: Option<Dialog>,
    preview: Option<Preview>,
    /// 仕切り線の位置（表示領域の幅に対する割合）。動かしていなければ None（真ん中）。
    pub(super) divider: Option<f32>,
}

enum Dialog {
    Resize(ResizeDialog),
    Canvas(CanvasDialog),
    Rotate(RotateDialog),
    Adjust(AdjustDialog),
}

/// 色の調整などの、加工する前の画像と、加工した画像。
#[derive(Default)]
struct Preview {
    /// 加工する前の画像。読み終えるまで None。
    base: Option<Arc<Base>>,
    histogram: Option<(Option<Area>, Arc<Histogram>)>,
    /// 画面に出す分の、加工した画像。何も変えないなら None。
    after: Option<Partial>,
    /// アニメーションで、止めておくフレーム。
    still: Option<Partial>,
    working: Option<Receiver<Result<Made, String>>>,
    /// OK を押したので、この加工ができたら決める。
    committing: Option<(Option<Area>, Adjust)>,
}

/// 加工する前の画像。
struct Base {
    doc: Arc<Document>,
    state: State,
    /// 透明な画素が無い。
    opaque: bool,
    /// 画面の色に直す変換。
    color: Option<ToSrgb>,
    /// 縮めた画像。拡大していて、画面に出す分を作り直す間に、その外に敷いておく。
    small: RgbaImage,
}

/// `Base::small` の、長いほうの辺の大きさ。
const SMALL_SIDE: u32 = 1024;

impl Base {
    fn new((doc, state): (Arc<Document>, State)) -> Self {
        let (width, height) = state.image.dimensions();
        let scale = SMALL_SIDE as f32 / width.max(height) as f32;
        let side = |v: u32| ((v as f32 * scale.min(1.0)).round() as u32).max(1);
        let params = Params {
            dst_width: side(width),
            dst_height: side(height),
            region: Region::full(side(width), side(height)),
            method: Method::Integra,
            linear_light: false,
        };
        Self {
            opaque: loader::is_opaque(&state.image),
            color: doc.to_srgb(),
            small: resample::resize(&state.image, &params),
            doc,
            state,
        }
    }

    /// 画面の色に直す。
    fn show(&self, rgba: &mut [u8]) {
        if let Some(color) = &self.color {
            color.clone().apply(rgba);
        }
    }

    /// `ready` は、同じ加工をしたときに用意したもの（あれば使い回す）。
    fn make(
        &self,
        ctx: &egui::Context,
        change: Key,
        ready: Option<Arc<Ready>>,
        key: ScaleKey,
    ) -> Partial {
        let by = change.as_ref().map(|(area, adjust)| (*area, adjust));
        let image = &self.state.image;
        let ready =
            ready.or_else(|| by.map(|(area, adjust)| Arc::new(Ready::new(image, area, adjust))));
        let params = &key.params;
        let show = |p: &mut [u8]| self.show(p);
        let out = adjust::scaled(image, ready.as_deref(), params, self.opaque, show);
        let whole = params.region == Region::full(params.dst_width, params.dst_height);
        let under = (!whole).then(|| {
            let size = self.state.image.dimensions();
            let mut small = match by {
                Some((area, adjust)) => adjust::run_small(&self.small, size, area, adjust),
                None => self.small.clone(),
            };
            self.show(&mut small);
            let size = [small.width() as usize, small.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, &small);
            ctx.load_texture("adjust-under", color, TextureOptions::LINEAR)
        });
        Partial {
            change,
            ready,
            scaled: scaler::upload(ctx, &out, key),
            under,
        }
    }
}

/// 加工した画像のうち、画面に出す分。
pub(super) struct Partial {
    change: Key,
    ready: Option<Arc<Ready>>,
    pub(super) scaled: Scaled,
    /// `scaled` が画像の一部だけのとき、その外に敷く、縮めた画像。
    pub(super) under: Option<TextureHandle>,
}

/// 何をした画像か。None なら、元のまま（アニメーションのフレーム）。
type Key = Option<(Option<Area>, Adjust)>;

/// 別のスレッドで作ったもの。
struct Made {
    base: Arc<Base>,
    histogram: Option<(Option<Area>, Arc<Histogram>)>,
    partial: Option<Partial>,
    /// 決めた加工をした、画像の全体。
    whole: Option<(State, LoadedImage)>,
}

impl Adjusting {
    pub fn is_open(&self) -> bool {
        self.dialog.is_some() || self.preview.is_some()
    }

    /// 決めた加工ができるのを待っている。
    pub fn is_committing(&self) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|p| p.committing.is_some())
    }

    /// 今の見比べ方。
    pub(super) fn compare(&self) -> Compare {
        match &self.dialog {
            Some(Dialog::Adjust(d)) if d.draft.preview => d.draft.compare,
            _ => Compare::None,
        }
    }

    /// 変更後の画像。元のままなら None。
    pub(super) fn after(&self) -> Option<&Partial> {
        let preview = self.preview.as_ref()?;
        preview.after.as_ref().or(preview.still.as_ref())
    }

    /// 変更前の画像を、表示中の画像の代わりに描くなら、それ。
    pub(super) fn still(&self) -> Option<&Partial> {
        self.preview.as_ref()?.still.as_ref()
    }

    /// 調整の画面を出している間の、画像の `x`, `y` の色。`before` なら変更前。表示中の画像の色で
    /// よければ None。
    pub(super) fn pixel(&self, x: u32, y: u32, before: bool) -> Option<[u8; 4]> {
        let base = self.preview.as_ref()?.base.as_ref()?;
        let shown = if before { self.still() } else { self.after() };
        let image = &base.state.image;
        if x >= image.width() || y >= image.height() {
            return None;
        }
        let mut pixel = match &shown?.ready {
            Some(ready) => ready.pixel(image, x, y),
            None => image.get_pixel(x, y).0,
        };
        base.show(&mut pixel);
        Some(pixel)
    }

    /// 別の画像に替わったので、やめる。
    pub(super) fn forget(&mut self) {
        if self.preview.is_some() {
            self.dialog = None;
            self.preview = None;
        }
    }
}

impl SabiApp {
    /// 表示中の画像の解像度（DPI）。編集していなければ、ファイルから読む。
    pub(super) fn known_dpi(&self) -> Option<(f32, f32)> {
        if let Some(dpi) = self.editing.dpi() {
            return dpi;
        }
        let img = self.image.as_ref()?;
        let turned = img.quarter_turns % 2 == 1;
        print::known_dpi(&img.path).map(|(x, y)| if turned { (y, x) } else { (x, y) })
    }

    pub(super) fn apply_adjust_action(&mut self, ctx: &egui::Context, action: Action) {
        if !self.can_edit() {
            return;
        }
        let Some(img) = &self.image else { return };
        let size = (img.width, img.height);
        let draft = self.settings.size.clone();
        let adjust = |kind| AdjustDialog::new(kind, self.settings.adjust.clone());
        let dialog = match action {
            Action::Adjust(preset) => {
                let op = Op::Adjust(self.selected(), preset.adjust());
                self.start_step(ctx, Step::Op(op));
                return;
            }
            Action::ShowResize => Dialog::Resize(ResizeDialog::new(draft, size, self.known_dpi())),
            Action::ShowCanvas => Dialog::Canvas(CanvasDialog::new(draft, size, self.known_dpi())),
            Action::ShowRotate => Dialog::Rotate(RotateDialog::new(draft)),
            Action::ShowLevels => Dialog::Adjust(adjust(Kind::Levels)),
            Action::ShowBrightness => Dialog::Adjust(adjust(Kind::Brightness)),
            Action::ShowHue => Dialog::Adjust(adjust(Kind::Hue)),
            Action::ShowSharpen => Dialog::Adjust(adjust(Kind::Sharpen)),
            Action::ShowBlur => Dialog::Adjust(adjust(Kind::Blur)),
            _ => return,
        };
        if matches!(dialog, Dialog::Adjust(_)) {
            self.folder_search = None;
            self.adjusting.preview = Some(Preview::default());
        }
        self.adjusting.dialog = Some(dialog);
    }

    /// ダイアログを閉じ、元の表示に戻す。開いていなければ false。
    pub(super) fn close_adjusting(&mut self) -> bool {
        if self.adjusting.is_committing() {
            return true;
        }
        let was_open = self.adjusting.is_open();
        if let Some(Dialog::Adjust(d)) = self.adjusting.dialog.take() {
            // 見比べ方は、やめたときも覚えておく。
            self.settings.adjust.compare = d.draft.compare;
        }
        drop_later(self.adjusting.preview.take());
        was_open
    }

    pub(super) fn adjust_windows(&mut self, ctx: &egui::Context) {
        if self.adjusting.is_committing() {
            self.follow_preview(ctx, None);
            return;
        }
        let Some(mut dialog) = self.adjusting.dialog.take() else {
            return;
        };
        let (outcome, op, draft) = match &mut dialog {
            Dialog::Resize(d) => (d.show(ctx, &self.i18n), d.op(), &d.draft),
            Dialog::Canvas(d) => (d.show(ctx, &self.i18n), d.op(), &d.draft),
            Dialog::Rotate(d) => (d.show(ctx, &self.i18n), d.op(), &d.draft),
            Dialog::Adjust(_) => {
                self.adjust_window(ctx, dialog);
                return;
            }
        };
        match outcome {
            Outcome::Open => self.adjusting.dialog = Some(dialog),
            Outcome::Close => {}
            Outcome::Go => {
                self.settings.size = draft.clone();
                if let Some(op) = op {
                    self.start_step(ctx, Step::Op(op));
                }
            }
        }
    }

    fn adjust_window(&mut self, ctx: &egui::Context, mut dialog: Dialog) {
        let Dialog::Adjust(d) = &mut dialog else {
            return;
        };
        let area = self.selected();
        let histogram = self.adjusting.preview.as_ref();
        let histogram = histogram.and_then(|p| p.histogram.as_ref());
        let histogram = histogram.filter(|h| h.0 == area).map(|h| h.1.clone());
        let outcome = d.show(ctx, &self.i18n, self.image_area, histogram.as_deref());
        let change: Key = d.adjust().map(|adjust| (area, adjust));
        match outcome {
            Outcome::Open => {
                let wanted = Wanted {
                    histogram: d.needs_histogram().then_some(area),
                    change: d.draft.preview.then_some(change),
                };
                self.adjusting.dialog = Some(dialog);
                self.follow_preview(ctx, Some(wanted));
            }
            Outcome::Close => {
                self.adjusting.dialog = Some(dialog);
                self.close_adjusting();
            }
            Outcome::Go => {
                self.settings.adjust = d.draft.clone();
                match (&mut self.adjusting.preview, change) {
                    (Some(preview), change @ Some(_)) => {
                        preview.committing = change;
                        // できるまで、見比べ方を変えずに待つ。
                        self.adjusting.dialog = Some(dialog);
                        self.follow_preview(ctx, None);
                    }
                    _ => {
                        self.close_adjusting();
                    }
                }
            }
        }
    }

    /// できた画像を受け取り、足りないものを作り始める。
    fn follow_preview(&mut self, ctx: &egui::Context, wanted: Option<Wanted>) {
        let Some(mut preview) = self.adjusting.preview.take() else {
            return;
        };
        if let Some(rx) = &preview.working {
            match rx.try_recv() {
                Ok(Ok(made)) => {
                    preview.working = None;
                    if let Some((state, image)) = made.whole {
                        self.adjusting.dialog = None;
                        let old = self.swap_shown(image);
                        let base = (made.base.doc.clone(), made.base.state.clone());
                        self.editing.adopt(base, state, &self.settings.edit);
                        drop_later((old, preview, made.base));
                        return;
                    }
                    preview.base = Some(made.base);
                    preview.histogram = made.histogram.or(preview.histogram);
                    // 作っている間に値が変わっていても、動かしている手に付いてくるように出す。
                    match made.partial {
                        Some(p) if p.change.is_some() => preview.after = Some(p),
                        Some(p) => preview.still = Some(p),
                        None => {}
                    }
                }
                Err(TryRecvError::Empty) => {}
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    self.adjusting.dialog = None;
                    let args = [("reason", "stopped")];
                    self.show_toast(ctx, self.i18n.tr_args("edit-error", &args));
                    return;
                }
            }
        }
        let committing = preview.committing.clone();
        let mut work = Work::default();
        if committing.is_some() {
            work.whole = committing;
        } else {
            let wanted = wanted.unwrap_or_default();
            // 何も変えないなら、元の画像を描く。ただし、動いているものは、加工するフレームで止めておく。
            let animated = self.image.as_ref().is_some_and(|img| img.stream.is_some());
            if !matches!(wanted.change, Some(Some(_))) {
                preview.after = None;
            }
            if wanted.change.is_none() || !animated {
                preview.still = None;
            }
            let known = preview.histogram.as_ref().map(|h| h.0);
            work.histogram = wanted.histogram.filter(|area| known != Some(*area));
            if let Some(change) = wanted.change {
                let plan = self.plan_now(ctx);
                let stale = |p: &Option<Partial>, change: &Key| match (p, &plan) {
                    (Some(p), Some(plan)) => {
                        let moved = !same_view(&p.scaled.key.params, plan);
                        p.change != *change || (moved && !self.fast_zoom)
                    }
                    (None, Some(_)) => true,
                    (_, None) => false,
                };
                let next = if change.is_some() && stale(&preview.after, &change) {
                    Some(change)
                } else {
                    (animated && stale(&preview.still, &None)).then_some(None)
                };
                work.partial = next.zip(plan.map(|p| p.params)).map(|(change, params)| {
                    let same = preview.after.as_ref().filter(|p| p.change == change);
                    let ready = same.and_then(|p| p.ready.clone());
                    (change, ready, params)
                });
            }
        }
        if preview.working.is_none()
            && !self.editing.is_working()
            && (preview.base.is_none() || work.is_needed())
        {
            preview.working = self.start_preview(ctx, preview.base.clone(), work);
        }
        self.adjusting.preview = Some(preview);
    }

    /// 今の表示に合わせた、拡大縮小の計画。見えていなければ None。
    fn plan_now(&self, ctx: &egui::Context) -> Option<ScalePlan> {
        let rules = self.scale_rules(ctx);
        let img = self.image.as_ref()?;
        let rect = snap_rect(self.image_rect(ctx)?, rules.ppp);
        let manual = self.view.manual_zoom.is_some();
        rules.plan((img.width, img.height), rect, self.image_area, manual)
    }

    fn start_preview(
        &self,
        ctx: &egui::Context,
        base: Option<Arc<Base>>,
        work: Work,
    ) -> Option<Receiver<Result<Made, String>>> {
        let current = match base {
            Some(_) => None,
            None => self.editing.current(),
        };
        let opener = match (&base, &current) {
            (None, None) => Some(self.opener(ctx)?),
            _ => None,
        };
        let img = self.image.as_ref()?;
        let (path, version, look) = (img.path.clone(), img.version, img.look());
        let options = self.load_options(ctx);
        // OK のあとは、見比べるのをやめて、表示領域の全体に出す。
        let prescale = self.prescale_same(ctx, self.view_area);
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let make = || {
                let base = match (base, current, opener) {
                    (Some(base), ..) => base,
                    (None, Some(current), _) => Arc::new(Base::new(current)),
                    (None, None, Some(opener)) => {
                        let (doc, state) = opener.open()?;
                        Arc::new(Base::new((Arc::new(doc), state)))
                    }
                    (None, None, None) => return Err("no image".to_owned()),
                };
                let histogram = work.histogram.map(|area| {
                    let histogram = Histogram::of(&base.state.image, area);
                    (area, Arc::new(histogram))
                });
                let partial = work.partial.map(|(change, ready, params)| {
                    let key = ScaleKey {
                        path,
                        version,
                        params,
                    };
                    base.make(&repaint, change, ready, key)
                });
                let whole = work.whole.map(|(area, adjust)| {
                    let state = base.state.apply(&Op::Adjust(area, adjust), &base.doc);
                    let shown = base.doc.shown(&state.image);
                    let image =
                        loader::from_pixels(&repaint, look, state.id, shown, &options, &prescale);
                    (state, image)
                });
                Ok(Made {
                    base,
                    histogram,
                    partial,
                    whole,
                })
            };
            let _ = tx.send(loader::catch_panic(make));
            repaint.request_repaint();
        });
        Some(rx)
    }
}

/// 今の設定で、要るもの。
#[derive(Default)]
struct Wanted {
    /// この範囲の、値ごとの画素の数。
    histogram: Option<Option<Area>>,
    /// 画面に出す加工。出さないなら None。
    change: Option<Key>,
}

/// 別のスレッドで作るもの。
#[derive(Default)]
struct Work {
    histogram: Option<Option<Area>>,
    /// 画面に出す分と、その加工のために前に用意したもの。
    partial: Option<(Key, Option<Arc<Ready>>, Params)>,
    /// 決めた加工をした、画像の全体。
    whole: Option<(Option<Area>, Adjust)>,
}

impl Work {
    fn is_needed(&self) -> bool {
        self.histogram.is_some() || self.partial.is_some() || self.whole.is_some()
    }
}

/// 大きなメモリの解放は時間がかかるので、画面のスレッドでは行わない。
fn drop_later<T: Send + 'static>(unneeded: T) {
    std::thread::spawn(move || drop(unneeded));
}
