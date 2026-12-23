//! 画像全体や範囲を加工するダイアログ（シート No.60〜No.72）。色の調整などは、画像を見ながら決められるように、
//! 加工した画像を別のスレッドで作って、一時的に表示する。

use super::edit::Step;
use super::*;
use crate::adjust::Histogram;
use crate::adjust_dialogs::{AdjustDialog, Kind};
use crate::edit::{Document, Op, State};
use crate::edit_dialogs::Outcome;
use crate::print;
use crate::select::Area;
use crate::size_dialogs::{CanvasDialog, ResizeDialog, RotateDialog};

#[derive(Default)]
pub struct Adjusting {
    dialog: Option<Dialog>,
    preview: Option<Preview>,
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
    base: Option<(Arc<Document>, State)>,
    histogram: Option<(Option<Area>, Arc<Histogram>)>,
    /// 加工した画像を出している間、元の表示をしまっておくところ。
    original: Option<LoadedImage>,
    /// 出している、加工した画像。
    shown: Option<(Key, State)>,
    working: Option<Receiver<Result<Made, String>>>,
    /// OK を押したので、この加工ができたら決める。
    committing: Option<Key>,
}

/// 何をした画像か。`Op` が None なら、元のまま（アニメーションのフレーム）。
type Key = Option<(Option<Area>, crate::adjust::Adjust)>;

struct Made {
    base: (Arc<Document>, State),
    histogram: Option<(Option<Area>, Arc<Histogram>)>,
    image: Option<(Key, State, LoadedImage)>,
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

    /// 別の画像に替わったので、やめる。
    pub(super) fn forget(&mut self) {
        if self.preview.is_some() {
            *self = Self::default();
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
        self.adjusting.dialog = None;
        if let Some(mut preview) = self.adjusting.preview.take() {
            self.show_original(&mut preview);
        }
        was_open
    }

    /// 加工した画像を出していれば、元の表示に戻す。
    fn show_original(&mut self, preview: &mut Preview) {
        preview.shown = None;
        if let Some(original) = preview.original.take() {
            drop_later(self.swap_shown(original));
        }
    }

    pub(super) fn adjust_windows(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.adjusting.dialog.take() else {
            self.follow_preview(ctx, None);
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
        let key: Key = d.adjust().map(|adjust| (area, adjust));
        match outcome {
            Outcome::Open => {
                let wanted = Wanted {
                    histogram: d.needs_histogram().then_some(area),
                    image: d.draft.preview.then_some(key),
                };
                self.adjusting.dialog = Some(dialog);
                self.follow_preview(ctx, Some(wanted));
            }
            Outcome::Close => {
                self.close_adjusting();
            }
            Outcome::Go => {
                self.settings.adjust = d.draft.clone();
                match (&mut self.adjusting.preview, key) {
                    (Some(preview), key @ Some(_)) => {
                        preview.committing = Some(key);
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
        let wanted = match &preview.committing {
            Some(key) => Wanted {
                histogram: None,
                image: Some(key.clone()),
            },
            None => wanted.unwrap_or_default(),
        };
        if let Some(rx) = &preview.working {
            match rx.try_recv() {
                Ok(Ok(made)) => {
                    preview.working = None;
                    preview.base = Some(made.base);
                    preview.histogram = made.histogram.or(preview.histogram);
                    // 作っている間に値が変わっていても、動かしている手に付いてくるように出す。
                    if let Some((key, state, image)) = made.image
                        && wanted.image.is_some()
                    {
                        let old = self.swap_shown(image);
                        match preview.original {
                            Some(_) => drop_later(old),
                            None => preview.original = old,
                        }
                        preview.shown = Some((key, state));
                    }
                }
                Err(TryRecvError::Empty) => {}
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    self.show_original(&mut preview);
                    self.adjusting.dialog = None;
                    let args = [("reason", "stopped")];
                    self.show_toast(ctx, self.i18n.tr_args("edit-error", &args));
                    return;
                }
            }
        }
        if let Some(key) = &preview.committing
            && preview.shown.as_ref().is_some_and(|s| s.0 == *key)
        {
            if let (Some(base), Some((_, state))) = (preview.base, preview.shown) {
                self.editing.adopt(base, state, &self.settings.edit);
            }
            drop_later(preview.original);
            return;
        }
        // 何も変えないなら、元の表示に戻す。ただし、動いているものは、加工するフレームで止めておく。
        let animated = preview.original.as_ref().or(self.image.as_ref());
        let animated = animated.is_some_and(|img| img.stream.is_some());
        let image = wanted.image.filter(|key| key.is_some() || animated);
        if image.is_none() {
            self.show_original(&mut preview);
        }
        let image = image.filter(|key| preview.shown.as_ref().is_none_or(|s| s.0 != *key));
        let known = preview.histogram.as_ref().map(|h| h.0);
        let histogram = wanted.histogram.filter(|area| known != Some(*area));
        if preview.working.is_none()
            && !self.editing.is_working()
            && (preview.base.is_none() || image.is_some() || histogram.is_some())
        {
            preview.working = self.start_preview(ctx, preview.base.clone(), histogram, image);
        }
        self.adjusting.preview = Some(preview);
    }

    fn start_preview(
        &self,
        ctx: &egui::Context,
        base: Option<(Arc<Document>, State)>,
        histogram: Option<Option<Area>>,
        wanted: Option<Key>,
    ) -> Option<Receiver<Result<Made, String>>> {
        let base = base.or_else(|| self.editing.current());
        let opener = match base {
            Some(_) => None,
            None => Some(self.opener(ctx)?),
        };
        let look = self.image.as_ref()?.look();
        let options = self.load_options(ctx);
        let prescale = self.prescale_same(ctx);
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let make = || {
                let base = match (base, opener) {
                    (Some(base), _) => base,
                    (None, Some(opener)) => opener.open().map(|(d, s)| (Arc::new(d), s))?,
                    (None, None) => return Err("no image".to_owned()),
                };
                let (doc, state) = &base;
                let histogram =
                    histogram.map(|area| (area, Arc::new(Histogram::of(&state.image, area))));
                let image = wanted.map(|key| {
                    let state = match &key {
                        Some((area, adjust)) => {
                            state.apply(&Op::Adjust(*area, adjust.clone()), doc)
                        }
                        None => state.clone(),
                    };
                    let shown = doc.shown(&state.image);
                    let image =
                        loader::from_pixels(&repaint, look, state.id, shown, &options, &prescale);
                    (key, state, image)
                });
                Ok(Made {
                    base,
                    histogram,
                    image,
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
    image: Option<Key>,
}

/// 大きなメモリの解放は時間がかかるので、画面のスレッドでは行わない。
fn drop_later(image: Option<LoadedImage>) {
    std::thread::spawn(move || drop(image));
}
