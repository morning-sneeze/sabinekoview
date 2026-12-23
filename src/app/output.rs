//! 表示中の画像を、アプリの外に渡す（もう1つ起動して送る・壁紙にする）。

use super::*;
use crate::launch;
use crate::wallpaper::{self, Placement, Way};

/// 裏で用意している仕事。終わったら、失敗したときの理由を送る。
#[derive(Default)]
pub struct Output {
    sending: Option<Receiver<Result<(), String>>>,
    wallpaper: Option<Receiver<Result<(), wallpaper::Failure>>>,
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
                _ => None,
            };
            if let Some(note) = note {
                item = item.on_hover_text(self.i18n.tr(note));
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
        self.show_toast(ctx, self.i18n.tr("wallpaper-preparing"));
    }

    fn show_wallpaper_error(&mut self, ctx: &egui::Context, reason: &str) {
        let args = [("reason", reason)];
        self.show_toast(ctx, self.i18n.tr_args("wallpaper-error", &args));
    }

    pub(super) fn remove_wallpaper(&mut self, ctx: &egui::Context) {
        // 壁紙を用意している間は、書いている途中の画像を消さない。
        if self.output.wallpaper.is_some() {
            return;
        }
        let Some(dir) = self.settings_dir() else {
            return;
        };
        if wallpaper::files(dir).next().is_none() {
            return;
        }
        match wallpaper::remove_files(dir) {
            Ok(()) => self.show_toast(ctx, self.i18n.tr("wallpaper-removed")),
            Err(e) => {
                let reason = e.to_string();
                let args = [("reason", reason.as_str())];
                self.show_toast(ctx, self.i18n.tr_args("wallpaper-remove-error", &args));
            }
        }
    }

    fn follow_wallpaper(&mut self, ctx: &egui::Context) {
        use wallpaper::Failure;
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
            Ok(()) => self.show_toast(ctx, self.i18n.tr("wallpaper-done")),
            Err(Failure::Canceled) => self.toast = None,
            Err(Failure::Unsupported) => {
                self.show_toast(ctx, self.i18n.tr("wallpaper-unsupported"));
            }
            Err(Failure::Failed(reason)) => self.show_wallpaper_error(ctx, &reason),
        }
    }

    /// 裏の仕事が終わっていれば、続きをする。最小化中も呼ぶこと。
    pub(super) fn follow_output(&mut self, ctx: &egui::Context) {
        self.follow_wallpaper(ctx);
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
