//! 画像全体を加工するダイアログ（シート No.60〜No.63）。

use super::edit::Step;
use super::*;
use crate::edit_dialogs::Outcome;
use crate::print;
use crate::size_dialogs::{CanvasDialog, ResizeDialog, RotateDialog};

#[derive(Default)]
pub struct Adjusting {
    dialog: Option<Dialog>,
}

enum Dialog {
    Resize(ResizeDialog),
    Canvas(CanvasDialog),
    Rotate(RotateDialog),
}

impl Adjusting {
    pub fn is_open(&self) -> bool {
        self.dialog.is_some()
    }

    pub fn close(&mut self) -> bool {
        self.dialog.take().is_some()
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

    pub(super) fn apply_adjust_action(&mut self, action: Action) {
        if !self.can_edit() {
            return;
        }
        let Some(img) = &self.image else { return };
        let size = (img.width, img.height);
        let draft = self.settings.size.clone();
        self.adjusting.dialog = Some(match action {
            Action::ShowResize => Dialog::Resize(ResizeDialog::new(draft, size, self.known_dpi())),
            Action::ShowCanvas => Dialog::Canvas(CanvasDialog::new(draft, size, self.known_dpi())),
            Action::ShowRotate => Dialog::Rotate(RotateDialog::new(draft)),
            _ => return,
        });
    }

    pub(super) fn adjust_windows(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.adjusting.dialog.take() else {
            return;
        };
        let (outcome, op, draft) = match &mut dialog {
            Dialog::Resize(d) => (d.show(ctx, &self.i18n), d.op(), &d.draft),
            Dialog::Canvas(d) => (d.show(ctx, &self.i18n), d.op(), &d.draft),
            Dialog::Rotate(d) => (d.show(ctx, &self.i18n), d.op(), &d.draft),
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
}
