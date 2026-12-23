//! 表示中の画像を、アプリの外に渡す（もう1つ起動して送る・壁紙にする・印刷する）。

use super::*;
use crate::launch;
use crate::print::{
    self, Printer,
    dialog::{PrintDialog, Subject},
};
use crate::wallpaper::{self, Placement, Way};

/// 裏で用意している仕事。終わったら、失敗したときの理由を送る。
#[derive(Default)]
pub struct Output {
    sending: Option<Receiver<Result<(), String>>>,
    wallpaper: Option<Receiver<Result<wallpaper::Done, wallpaper::Failure>>>,
    /// 用意しているのは、壁紙を外すこと。
    removing_wallpaper: bool,
    /// 印刷の画面。
    pub(super) print: Option<PrintDialog>,
    printing: Option<Receiver<Result<print::Done, print::Failure>>>,
    /// 選んだプリンター。閉じるまで覚えておく。
    printer: Option<Printer>,
    /// 閉じようとしたので、印刷に出し終わったら閉じる。
    close_after_print: bool,
    /// 作った PDF を開けなかった理由。
    pdf_error: Arc<Mutex<Option<String>>>,
}

/// 表示中の画像の画素。無ければ、使うときに読む（別のスレッドで `read` を呼ぶこと）。
pub enum ShownImage {
    Ready(Source),
    Frame(ColorImage),
    File {
        path: PathBuf,
        partner: Option<PathBuf>,
        options: LoadOptions,
    },
}

impl ShownImage {
    /// 表示している向きの、原寸の画素（SVG は図形のまま）。
    pub fn read(self) -> Result<Source, String> {
        match self {
            Self::Ready(source) => Ok(source),
            Self::Frame(frame) => {
                let [width, height] = frame.resolution().map(|n| n as u32);
                let pixels = frame.pixels().iter();
                let raw = pixels.flat_map(|p| p.to_srgba_unmultiplied()).collect();
                let image = image::RgbaImage::from_raw(width, height, raw);
                let image = image.ok_or("unexpected frame size")?;
                Ok(Source::Pixels(Arc::new(image)))
            }
            Self::File {
                path,
                partner,
                options,
            } => loader::read_shown(path, partner, options).map(Source::Pixels),
        }
    }
}

/// 原寸の画素にする。
pub fn pixels(source: Source) -> Result<Arc<image::RgbaImage>, String> {
    match source {
        Source::Pixels(image) => Ok(image),
        Source::Drawing(drawing) => drawing.draw().map(Arc::new),
    }
}

impl SabiApp {
    /// 表示中の画像。アニメーションは、今見えているフレーム。
    pub(super) fn shown_image(&self, ctx: &egui::Context) -> Option<ShownImage> {
        let img = self.image.as_ref()?;
        if img.shown_frame > 0
            && let Some(frame) = self.anim_history.current()
            && frame.index == img.shown_frame
            && let Some(image) = frame.images.first()
        {
            return Some(ShownImage::Frame(image.clone()));
        }
        Some(match &img.source {
            Some(source) => ShownImage::Ready(source.clone()),
            None => ShownImage::File {
                path: img.path.clone(),
                partner: img.partner.clone(),
                options: self.load_options(ctx),
            },
        })
    }

    pub(super) fn open_window(&mut self, ctx: &egui::Context, what: launch::NewWindow) {
        if let Err(reason) = launch::open_window(what) {
            self.show_window_error(ctx, &reason);
        }
    }

    fn show_window_error(&mut self, ctx: &egui::Context, reason: &str) {
        let args = [("reason", reason)];
        self.show_toast(ctx, self.i18n.tr_args("new-window-error", &args));
    }

    pub(super) fn new_window(&mut self, ctx: &egui::Context, what: NewWindow) {
        match what {
            NewWindow::Blank => self.open_window(ctx, launch::NewWindow::Blank),
            NewWindow::SameFile => {
                if let Some(path) = self.target_file().map(Path::to_path_buf) {
                    self.open_window(ctx, launch::NewWindow::File(&path));
                }
            }
            NewWindow::SendImage => {
                if self.output.sending.is_some() {
                    return;
                }
                let Some(image) = self.shown_image(ctx) else {
                    return;
                };
                let (tx, rx) = channel();
                let repaint = ctx.clone();
                std::thread::spawn(move || {
                    let copied = image
                        .read()
                        .and_then(pixels)
                        .and_then(|image| source::copy_image(&image));
                    let _ = tx.send(copied);
                    repaint.request_repaint();
                });
                self.output.sending = Some(rx);
                self.show_toast(ctx, self.i18n.tr("new-window-preparing"));
            }
        }
    }

    pub(super) fn show_print(&mut self, ctx: &egui::Context) {
        if self.output.print.is_some() {
            return;
        }
        if self.output.printing.is_some() {
            self.show_toast(ctx, self.i18n.tr("print-busy"));
            return;
        }
        let (Some(img), Some(image)) = (&self.image, self.shown_image(ctx)) else {
            return;
        };
        // 編集していれば、変えた解像度を使う。
        let edited = self.editing.dpi();
        let default = (print::DEFAULT_DPI, print::DEFAULT_DPI);
        let subject = Subject {
            image,
            path: img.path.clone(),
            dpi: edited.map(|dpi| dpi.unwrap_or(default)),
            title: self.shown_name(&img.path, false),
        };
        self.output.print = Some(PrintDialog::new(
            ctx,
            subject,
            &self.settings.print,
            self.output.printer.clone(),
            self.owner,
        ));
    }

    pub(super) fn print_window(&mut self, ctx: &egui::Context) {
        use print::dialog::Outcome;
        let Some(dialog) = &mut self.output.print else {
            return;
        };
        let outcome = dialog.show(ctx, &self.i18n);
        if outcome == Outcome::Open {
            return;
        }
        self.output.printer = dialog.printer();
        let dialog = self.output.print.take();
        if outcome != Outcome::Print {
            return;
        }
        let Some(dialog) = dialog else {
            return;
        };
        self.settings.print = dialog.draft.clone();
        let Some((job, printer, copies)) = dialog.into_job() else {
            return;
        };
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(print::print(&job, printer.as_ref(), copies));
            repaint.request_repaint();
        });
        self.output.printing = Some(rx);
        self.show_toast(ctx, self.i18n.tr("print-preparing"));
    }

    /// 印刷が終わったら知らせる。途中で閉じようとしたら、出し終わるまで待つ。
    fn follow_print(&mut self, ctx: &egui::Context) {
        use print::{Done, Failure};
        let Some(rx) = &self.output.printing else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                // もう一度閉じようとしたら、待たずに閉じる（プリンターが答えないこともあるため）。
                if ctx.input(|i| i.viewport().close_requested()) && !self.output.close_after_print {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    self.output.close_after_print = true;
                    self.show_toast(ctx, self.i18n.tr("print-closing"));
                }
                return;
            }
            Err(TryRecvError::Disconnected) => Err(Failure::Failed("stopped".to_owned())),
        };
        self.output.printing = None;
        let close = std::mem::take(&mut self.output.close_after_print);
        let ok = result.is_ok();
        match result {
            Ok(Done::Printed) => self.show_toast(ctx, self.i18n.tr("print-done")),
            Ok(Done::Pdf(path)) => {
                let error = self.output.pdf_error.clone();
                let repaint = ctx.clone();
                os_open::open_file(&path, move |e| {
                    *error.lock().unwrap() = Some(e);
                    repaint.request_repaint();
                });
                self.show_toast(ctx, self.i18n.tr("print-pdf"));
            }
            Err(Failure::Canceled) => self.toast = None,
            Err(Failure::NoPrinter) => self.show_toast(ctx, self.i18n.tr("print-no-printer")),
            Err(Failure::NoRoom) => self.show_toast(ctx, self.i18n.tr("print-no-room")),
            Err(Failure::Failed(reason)) => self.show_print_error(ctx, &reason),
        }
        if close && ok {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn show_print_error(&mut self, ctx: &egui::Context, reason: &str) {
        let args = [("reason", reason)];
        self.show_toast(ctx, self.i18n.tr_args("print-error", &args));
    }

    fn settings_dir(&self) -> Option<&Path> {
        self.settings_path.as_deref()?.parent()
    }

    /// 「壁紙にする」の項目。
    pub(super) fn wallpaper_items(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let repaint = ui.ctx().clone();
        let way = wallpaper::known_way(move || repaint.request_repaint());
        let usable = self.image.is_some();
        let mut item = |ui: &mut egui::Ui, usable: bool, key: &str, action: Action| {
            let shortcut = self.keymap.label(action).to_owned();
            let button = egui::Button::new(self.i18n.tr(key)).shortcut_text(shortcut);
            let mut item = ui.add_enabled(usable, button);
            let note = match action {
                Action::SetWallpaper(Placement::Stretch) => Some("menu-wallpaper-stretch-note"),
                Action::SetWallpaper(Placement::Fill) if way == Some(Way::Direct) => {
                    Some("menu-wallpaper-fill-note")
                }
                Action::RemoveWallpaper => Some("menu-wallpaper-remove-note"),
                _ => None,
            };
            if let Some(note) = note {
                let args = [("app", app_info::APP_NAME)];
                item = item.on_hover_text(self.i18n.tr_args(note, &args));
            }
            if item.clicked() {
                actions.push(action);
            }
        };
        match way {
            None => {
                ui.weak(self.i18n.tr("wallpaper-checking"));
            }
            Some(Way::Unsupported) => {
                ui.weak(self.i18n.tr("wallpaper-unsupported"));
            }
            Some(Way::Portal) => {
                let action = Action::SetWallpaper(Placement::Fill);
                item(ui, usable, "menu-wallpaper-set", action);
                ui.weak(self.i18n.tr("wallpaper-portal-note"));
            }
            Some(Way::Direct) => {
                for (placement, key) in Placement::ALL {
                    item(ui, usable, key, Action::SetWallpaper(placement));
                }
            }
        }
        ui.separator();
        let any = self
            .settings_dir()
            .is_some_and(|dir| wallpaper::files(dir).next().is_some());
        item(ui, any, "menu-wallpaper-remove", Action::RemoveWallpaper);
    }

    pub(super) fn set_wallpaper(&mut self, ctx: &egui::Context, placement: Placement) {
        if self.output.wallpaper.is_some() {
            return;
        }
        let Some(image) = self.shown_image(ctx) else {
            return;
        };
        let Some(dir) = self.settings_dir().map(Path::to_path_buf) else {
            return;
        };
        let (tx, rx) = channel();
        let (repaint, owner) = (ctx.clone(), self.owner);
        std::thread::spawn(move || {
            let result = image
                .read()
                .and_then(pixels)
                .map_err(wallpaper::Failure::Failed)
                .and_then(|image| wallpaper::set(&image, &dir, placement, owner));
            let _ = tx.send(result);
            repaint.request_repaint();
        });
        self.output.wallpaper = Some(rx);
        self.output.removing_wallpaper = false;
        self.show_toast(ctx, self.i18n.tr("wallpaper-preparing"));
    }

    pub(super) fn remove_wallpaper(&mut self, ctx: &egui::Context) {
        // 壁紙を用意している間は、書いている途中の画像を消さない。
        if self.output.wallpaper.is_some() {
            return;
        }
        let Some(dir) = self.settings_dir().map(Path::to_path_buf) else {
            return;
        };
        if wallpaper::files(&dir).next().is_none() {
            return;
        }
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(wallpaper::remove(&dir));
            repaint.request_repaint();
        });
        self.output.wallpaper = Some(rx);
        self.output.removing_wallpaper = true;
    }

    fn follow_wallpaper(&mut self, ctx: &egui::Context) {
        use wallpaper::{Done, Failure};
        let Some(rx) = &self.output.wallpaper else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Failure::Failed("stopped".to_owned())),
        };
        self.output.wallpaper = None;
        match result {
            Ok(done) => {
                let key = match done {
                    Done::Set => "wallpaper-done",
                    Done::Removed => "wallpaper-removed",
                    Done::FilesOnly => "wallpaper-files-only",
                };
                self.show_toast(ctx, self.i18n.tr(key));
            }
            Err(Failure::Canceled) => self.toast = None,
            Err(Failure::Unsupported) => {
                self.show_toast(ctx, self.i18n.tr("wallpaper-unsupported"));
            }
            Err(Failure::CannotRemove) => {
                self.show_toast(ctx, self.i18n.tr("wallpaper-cannot-remove"));
            }
            Err(Failure::Failed(reason)) => {
                let key = match self.output.removing_wallpaper {
                    true => "wallpaper-remove-error",
                    false => "wallpaper-error",
                };
                let args = [("reason", reason.as_str())];
                self.show_toast(ctx, self.i18n.tr_args(key, &args));
            }
        }
    }

    /// 裏の仕事が終わっていれば、続きをする。最小化中も呼ぶこと。
    pub(super) fn follow_output(&mut self, ctx: &egui::Context) {
        self.follow_wallpaper(ctx);
        self.follow_print(ctx);
        let error = self.output.pdf_error.lock().unwrap().take();
        if let Some(reason) = error {
            self.show_print_error(ctx, &reason);
        }
        if let Some(rx) = &self.output.sending {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("stopped".to_owned()),
            };
            self.output.sending = None;
            self.toast = None;
            match result {
                Ok(()) => self.open_window(ctx, launch::NewWindow::Clipboard),
                Err(reason) => self.show_window_error(ctx, &reason),
            }
        }
    }
}
