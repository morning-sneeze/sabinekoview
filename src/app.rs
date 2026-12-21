//! 画面と操作。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{
    Color32, ColorImage, Key, Modifiers, Rect, Sense, TextureHandle, TextureOptions, Vec2,
    ViewportCommand, pos2, vec2,
};

use crate::anim_stream::Due;
use crate::app_info;
use crate::file_list::FileList;
use crate::fonts;
use crate::i18n::{I18n, Language};
use crate::loader::{LoadOptions, LoadedImage, Loader, Request};
use crate::settings::{self, LanguageSetting, Settings};
use crate::view::{self, DisplayMode, ViewState};

/// 画像のまわりの背景色。
const BACKGROUND: Color32 = Color32::from_gray(24);
/// 透明部分の市松模様の1マスの大きさ（論理ピクセル）。
const CHECKER_CELL: f32 = 8.0;
/// 注意の文字の色。
const WARN_COLOR: Color32 = Color32::from_rgb(0xe0, 0xb0, 0x40);
/// 一時的な知らせを出しておく秒数。
const TOAST_SECONDS: f64 = 4.0;
/// ホイール1段ぶんとみなすスクロール量（論理ピクセル）。
const WHEEL_STEP: f32 = 40.0;

/// メニューやキーから起こす操作。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Next,
    Prev,
    First,
    Last,
    ZoomIn,
    ZoomOut,
    ToggleOriginalFit,
    SetDisplayMode(DisplayMode),
    ToggleFullscreen,
    LeaveFullscreen,
    ToggleMenuBar,
    ToggleStatusBar,
    ToggleInterpolate,
    ToggleAnimate,
    ToggleAnimKeepTime,
    SetLanguage(LanguageSetting),
    ShowAbout,
    Exit,
}

pub struct SabiApp {
    settings: Settings,
    settings_path: Option<PathBuf>,
    i18n: I18n,
    os_locale: Option<String>,

    loader: Loader,
    next_request_id: u64,
    pending: Option<u64>,
    /// 読み込み中のファイル（先読みの結果がこれなら、そのまま表示に使う）。
    pending_path: Option<PathBuf>,
    /// 先読みした画像（表示中の前後のファイル）。
    cache: HashMap<PathBuf, LoadedImage>,
    /// 最後に動いた向き（+1 で次へ、-1 で前へ）。先に読む側を決める。
    direction: isize,
    /// アニメーションの表示中のフレームと、次のフレームに進む時刻（egui の時計で秒）。
    anim_frame: usize,
    anim_next: f64,

    list: FileList,
    image: Option<LoadedImage>,
    view: ViewState,
    checker: TextureHandle,

    /// 画面に出しておく知らせ（読み込みの失敗、設定の警告など）。
    error: Option<String>,
    warnings: Vec<String>,

    /// 使っているOSのフォント（バージョン情報に出す）。
    font_families: Vec<String>,
    fullscreen: bool,
    about_open: bool,
    title: String,
    wheel_accum: f32,
    image_area: Rect,
    /// 画像の上に一時的に出す知らせと、消す時刻（egui の時計で秒）。
    toast: Option<(String, f64)>,
    /// 起動時に開くファイル（最初の描画で開く）。
    initial_path: Option<PathBuf>,
}

impl SabiApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        settings: Settings,
        settings_path: Option<PathBuf>,
        warnings: Vec<String>,
        initial_path: Option<PathBuf>,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        // ダークテーマはOSの設定によらず常に使う。タイトルバーもWindowsではダークにする。
        ctx.set_theme(egui::ThemePreference::Dark);
        ctx.send_viewport_cmd(ViewportCommand::SetTheme(egui::SystemTheme::Dark));

        let (defs, report) = fonts::build_font_definitions(settings.font_file.as_deref());
        ctx.set_fonts(defs);

        let os_locale = sys_locale::get_locale();
        let i18n = I18n::new(Language::resolve(settings.language, os_locale.as_deref()));

        let mut warnings = warnings;
        if let Some(e) = report.user_font_error {
            warnings.push(e);
        }

        let checker = ctx.load_texture(
            "checker",
            ColorImage::from_rgba_unmultiplied(
                [2, 2],
                &[
                    0x66, 0x66, 0x66, 0xff, 0x99, 0x99, 0x99, 0xff, //
                    0x99, 0x99, 0x99, 0xff, 0x66, 0x66, 0x66, 0xff,
                ],
            ),
            TextureOptions {
                wrap_mode: egui::TextureWrapMode::Repeat,
                ..TextureOptions::NEAREST
            },
        );

        let mut app = Self {
            settings,
            settings_path,
            i18n,
            os_locale,
            loader: Loader::new(ctx.clone()),
            next_request_id: 0,
            pending: None,
            pending_path: None,
            cache: HashMap::new(),
            direction: 1,
            anim_frame: 0,
            anim_next: 0.0,
            list: FileList::default(),
            image: None,
            view: ViewState::default(),
            checker,
            error: None,
            warnings,
            font_families: report.used_families,
            fullscreen: false,
            about_open: false,
            title: String::new(),
            wheel_accum: 0.0,
            image_area: Rect::NOTHING,
            toast: None,
            initial_path: None,
        };
        // 設定の警告は翻訳が決まってから文章にする。
        app.translate_startup_warnings();
        // 最初の画像は、GPUのテクスチャの上限が分かる最初の描画のときに開く。
        app.initial_path = initial_path;
        app
    }

    fn translate_startup_warnings(&mut self) {
        for w in &mut self.warnings {
            if let Some(dir) = w.strip_prefix("readonly:") {
                *w = self.i18n.tr_args("warn-settings-readonly", &[("dir", dir)]);
            } else if let Some(reason) = w.strip_prefix("broken:") {
                *w = self
                    .i18n
                    .tr_args("warn-settings-broken", &[("reason", reason)]);
            }
        }
    }

    fn open_path(&mut self, ctx: &egui::Context, path: &Path) {
        match FileList::open(path) {
            Ok(list) if list.current().is_some() => {
                self.list = list;
                self.request_current(ctx);
            }
            _ => {
                let p = path.display().to_string();
                self.error = Some(self.i18n.tr_args("error-not-image", &[("path", &p)]));
            }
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
        }
    }

    fn new_id(&mut self) -> u64 {
        self.next_request_id += 1;
        self.next_request_id
    }

    /// 表示するファイルを読む。先読みしてあればすぐに出す。
    fn request_current(&mut self, ctx: &egui::Context) {
        let Some(path) = self.list.current().map(Path::to_path_buf) else {
            return;
        };
        if let Some(img) = self.cache.remove(&path) {
            self.pending = None;
            self.pending_path = None;
            self.show_image(ctx, img);
            return;
        }
        let id = self.new_id();
        self.pending = Some(id);
        self.pending_path = Some(path.clone());
        let options = self.load_options(ctx);
        self.loader.request(Request { id, path, options });
    }

    /// 読み込み条件が変わったとき：先読みを捨てて、表示中のファイルを読み直す。
    fn reload_current(&mut self, ctx: &egui::Context) {
        self.cache.clear();
        // 読み直している間も、今の画像は表示したままにする。
        self.request_current(ctx);
    }

    fn show_image(&mut self, ctx: &egui::Context, img: LoadedImage) {
        let now = ctx.input(|i| i.time);
        // 途中で切れた画像は、操作を止めずに知らせる（ステータスバーと、画像の上の一時的な表示）。
        self.toast = img.truncated.then(|| {
            let until = now + TOAST_SECONDS;
            (self.i18n.tr("warn-truncated"), until)
        });
        self.anim_frame = img.shown_frame;
        self.anim_next = now + img.frames[0].delay.as_secs_f64();
        if let Some(stream) = &img.stream {
            // 最初のフレームを出した今から、再生の時刻を数える。
            stream.sync(Duration::ZERO, Instant::now());
        }
        // 同じファイルの読み直し（補間などの設定を変えたとき）なら、倍率と位置はそのままにする。
        let reloaded = self.image.as_ref().is_some_and(|old| old.path == img.path);
        if let Some(old) = self.image.replace(img)
            && !reloaded
        {
            // 戻ったときにすぐ出せるよう、前の画像は先読みとして残す（あとで前後以外は捨てる）。
            self.cache.insert(old.path.clone(), old);
        }
        self.error = None;
        self.wheel_accum = 0.0;
        if !reloaded {
            self.view.reset();
        }
        self.prefetch_neighbors(ctx);
    }

    /// 前後のファイルを先読みする。動いている向きの側を先に読む。
    fn prefetch_neighbors(&mut self, ctx: &egui::Context) {
        let Some(i) = self.list.index else { return };
        let neighbors: Vec<PathBuf> = [i as isize + self.direction, i as isize - self.direction]
            .into_iter()
            .filter(|&j| j >= 0 && (j as usize) < self.list.len() && j as usize != i)
            .map(|j| self.list.files[j as usize].clone())
            .collect();
        self.cache.retain(|p, _| neighbors.contains(p));
        let options = self.load_options(ctx);
        let shown = self.image.as_ref().map(|img| img.path.clone());
        let todo: Vec<PathBuf> = neighbors
            .into_iter()
            .filter(|p| !self.cache.contains_key(p) && Some(p) != shown.as_ref())
            .collect();
        let reqs = todo
            .into_iter()
            .map(|path| Request {
                id: self.new_id(),
                path,
                options,
            })
            .collect();
        self.loader.prefetch(reqs);
    }

    fn poll_loader(&mut self, ctx: &egui::Context) {
        let options = self.load_options(ctx);
        while let Ok(resp) = self.loader.rx.try_recv() {
            if !resp.options.same_result(&options) {
                continue; // 条件が変わる前の結果は使わない。
            }
            let wanted = if resp.prefetch {
                self.pending_path.as_ref() == Some(&resp.path)
            } else {
                self.pending == Some(resp.id)
            };
            match (wanted, resp.result) {
                (true, Ok(img)) => {
                    self.pending = None;
                    self.pending_path = None;
                    self.show_image(ctx, img);
                }
                (true, Err(reason)) => {
                    self.pending = None;
                    self.pending_path = None;
                    self.image = None;
                    let file = resp.path.display().to_string();
                    self.error = Some(
                        self.i18n
                            .tr_args("error-load", &[("file", &file), ("reason", &reason)]),
                    );
                }
                (false, Ok(img)) if resp.prefetch => {
                    self.cache.insert(resp.path, img);
                }
                // 古い依頼の結果や、先読みの失敗は捨てる（表示するときに読み直してエラーを出す）。
                _ => {}
            }
        }
    }

    /// アニメーションを進める。次のフレームは再生しながら読むスレッドから受け取る。
    fn advance_animation(&mut self, ctx: &egui::Context) {
        let keep_time = self.settings.anim_keep_time;
        let Some(img) = &mut self.image else { return };
        let Some(stream) = &mut img.stream else {
            return;
        };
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
            let now = ctx.input(|i| i.time);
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
        let textures = &mut img.frames[0].textures;
        for (tex, image) in textures.iter_mut().zip(frame.images) {
            tex.set(image, img.texture_options);
        }
        img.frames[0].delay = frame.delay;
        img.shown_frame = frame.index;
        self.anim_frame = frame.index;
        if keep_time {
            // 全フレームを表示に切り替えたときは、ここから数える。
            self.anim_next = ctx.input(|i| i.time) + frame.delay.as_secs_f64();
            if let Some(t) = img.stream.as_ref().and_then(|s| s.pending_due()) {
                ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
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
        Some(
            self.view
                .scale(size, self.image_area.size(), self.settings.display_mode),
        )
    }

    fn apply(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Next | Action::Prev | Action::First | Action::Last => {
                self.direction = if matches!(action, Action::Prev | Action::First) {
                    -1
                } else {
                    1
                };
                let moved = match action {
                    Action::Next => self.list.step(1),
                    Action::Prev => self.list.step(-1),
                    Action::First => self.list.go_first(),
                    _ => self.list.go_last(),
                };
                if moved {
                    self.request_current(ctx);
                }
            }
            Action::ZoomIn | Action::ZoomOut => {
                if let (Some(size), Some(scale)) = (self.image_size(), self.current_scale()) {
                    let new = view::zoom_step(scale, action == Action::ZoomIn);
                    self.view.zoom_to(
                        new,
                        Vec2::ZERO,
                        size,
                        self.image_area,
                        self.settings.display_mode,
                    );
                }
            }
            Action::ToggleOriginalFit => {
                let at_original = self.current_scale() == Some(1.0);
                self.view.reset();
                if !at_original {
                    self.view.manual_zoom = Some(1.0);
                } else if self.settings.display_mode == DisplayMode::Original {
                    // 表示モードが「そのまま」のときは、ウィンドウに合わせる倍率へ切り替える。
                    if let Some(size) = self.image_size() {
                        self.view.manual_zoom = Some(view::fit_scale(
                            size,
                            self.image_area.size(),
                            DisplayMode::FitWindow,
                        ));
                    }
                }
            }
            Action::SetDisplayMode(mode) => {
                self.settings.display_mode = mode;
                self.view.reset();
            }
            Action::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
            }
            Action::LeaveFullscreen => {
                if self.fullscreen {
                    self.fullscreen = false;
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                }
            }
            Action::ToggleMenuBar => self.settings.show_menu_bar = !self.settings.show_menu_bar,
            Action::ToggleStatusBar => {
                self.settings.show_status_bar = !self.settings.show_status_bar
            }
            Action::ToggleInterpolate => {
                self.settings.interpolate_on_zoom_in = !self.settings.interpolate_on_zoom_in;
                // テクスチャの補間方法は作るときに決まるので読み直す。
                self.reload_current(ctx);
            }
            Action::ToggleAnimKeepTime => {
                self.settings.anim_keep_time = !self.settings.anim_keep_time
            }
            Action::ToggleAnimate => {
                self.settings.animate = !self.settings.animate;
                self.reload_current(ctx);
            }
            Action::SetLanguage(lang) => {
                self.settings.language = lang;
                self.i18n = I18n::new(Language::resolve(lang, self.os_locale.as_deref()));
            }
            Action::ShowAbout => self.about_open = true,
            Action::Exit => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }

    /// キー操作（段階2のキー設定までの仮の割り当て）。
    fn keyboard_actions(&self, ctx: &egui::Context) -> Vec<Action> {
        let bindings: &[(Modifiers, Key, Action)] = &[
            (Modifiers::NONE, Key::ArrowRight, Action::Next),
            (Modifiers::NONE, Key::PageDown, Action::Next),
            (Modifiers::NONE, Key::Space, Action::Next),
            (Modifiers::NONE, Key::ArrowLeft, Action::Prev),
            (Modifiers::NONE, Key::PageUp, Action::Prev),
            (Modifiers::NONE, Key::Backspace, Action::Prev),
            (Modifiers::NONE, Key::Home, Action::First),
            (Modifiers::NONE, Key::End, Action::Last),
            (Modifiers::NONE, Key::Plus, Action::ZoomIn),
            (Modifiers::NONE, Key::Equals, Action::ZoomIn),
            (Modifiers::NONE, Key::Minus, Action::ZoomOut),
            (Modifiers::NONE, Key::Num0, Action::ToggleOriginalFit),
            (Modifiers::NONE, Key::Enter, Action::ToggleFullscreen),
            (Modifiers::NONE, Key::F11, Action::ToggleFullscreen),
            (Modifiers::NONE, Key::Escape, Action::LeaveFullscreen),
        ];
        let mut actions = Vec::new();
        ctx.input_mut(|i| {
            for (m, k, a) in bindings {
                if i.consume_key(*m, *k) {
                    actions.push(*a);
                }
            }
        });
        actions
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let t = |k: &str| self.i18n.tr(k);
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(t("menu-file"), |ui| {
                if ui.button(t("menu-file-exit")).clicked() {
                    actions.push(Action::Exit);
                }
            });
            ui.menu_button(t("menu-view"), |ui| {
                for (mode, key) in [
                    (DisplayMode::FitWindow, "menu-view-fit-window"),
                    (DisplayMode::FitLargeOnly, "menu-view-fit-large-only"),
                    (DisplayMode::Original, "menu-view-original"),
                ] {
                    if ui
                        .radio(self.settings.display_mode == mode, t(key))
                        .clicked()
                    {
                        actions.push(Action::SetDisplayMode(mode));
                    }
                }
                ui.separator();
                for (key, action, shortcut) in [
                    ("menu-view-zoom-in", Action::ZoomIn, "+"),
                    ("menu-view-zoom-out", Action::ZoomOut, "-"),
                    (
                        "menu-view-toggle-original-fit",
                        Action::ToggleOriginalFit,
                        "0",
                    ),
                    ("menu-view-fullscreen", Action::ToggleFullscreen, "Enter"),
                ] {
                    if ui
                        .add(egui::Button::new(t(key)).shortcut_text(shortcut))
                        .clicked()
                    {
                        actions.push(action);
                    }
                }
                ui.separator();
                if ui
                    .checkbox(
                        &mut self.settings.interpolate_on_zoom_in.clone(),
                        t("menu-view-interpolate"),
                    )
                    .clicked()
                {
                    actions.push(Action::ToggleInterpolate);
                }
                if ui
                    .checkbox(&mut self.settings.animate.clone(), t("menu-view-animate"))
                    .clicked()
                {
                    actions.push(Action::ToggleAnimate);
                }
                if ui
                    .checkbox(
                        &mut self.settings.anim_keep_time.clone(),
                        t("menu-view-anim-keep-time"),
                    )
                    .on_hover_text(t("menu-view-anim-keep-time-tip"))
                    .clicked()
                {
                    actions.push(Action::ToggleAnimKeepTime);
                }
                if ui
                    .checkbox(
                        &mut self.settings.show_menu_bar.clone(),
                        t("menu-view-menu-bar"),
                    )
                    .clicked()
                {
                    actions.push(Action::ToggleMenuBar);
                }
                if ui
                    .checkbox(
                        &mut self.settings.show_status_bar.clone(),
                        t("menu-view-status-bar"),
                    )
                    .clicked()
                {
                    actions.push(Action::ToggleStatusBar);
                }
            });
            ui.menu_button(t("menu-list"), |ui| {
                for (key, action, shortcut) in [
                    ("menu-list-prev", Action::Prev, "←"),
                    ("menu-list-next", Action::Next, "→"),
                    ("menu-list-first", Action::First, "Home"),
                    ("menu-list-last", Action::Last, "End"),
                ] {
                    if ui
                        .add(egui::Button::new(t(key)).shortcut_text(shortcut))
                        .clicked()
                    {
                        actions.push(action);
                    }
                }
            });
            ui.menu_button(t("menu-other"), |ui| {
                ui.menu_button(t("menu-other-language"), |ui| {
                    if ui
                        .radio(
                            self.settings.language == LanguageSetting::Auto,
                            t("language-auto"),
                        )
                        .clicked()
                    {
                        actions.push(Action::SetLanguage(LanguageSetting::Auto));
                    }
                    for lang in Language::ALL {
                        let setting = lang.as_setting();
                        if ui
                            .radio(self.settings.language == setting, lang.native_name())
                            .clicked()
                        {
                            actions.push(Action::SetLanguage(setting));
                        }
                    }
                });
                if ui.button(t("menu-other-about")).clicked() {
                    actions.push(Action::ShowAbout);
                }
            });
        });
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(img) = &self.image {
                let name = img
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ui.label(name);
                ui.separator();
                ui.label(format!("{} × {}", img.width, img.height));
                ui.separator();
                if img.is_animated() {
                    let count = img
                        .frame_count()
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "…".to_owned());
                    ui.label(self.i18n.tr_args(
                        "status-frame",
                        &[
                            ("frame", &(self.anim_frame + 1).to_string()),
                            ("count", &count),
                        ],
                    ))
                    .on_hover_text(self.anim_stats_text());
                    ui.separator();
                }
                if let Some(i) = self.list.index {
                    ui.label(format!("{} / {}", i + 1, self.list.len()));
                    ui.separator();
                }
                if let Some(scale) = self.current_scale() {
                    let percent = format!("{:.1}", scale * 100.0)
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_owned();
                    ui.label(self.i18n.tr_args("status-zoom", &[("percent", &percent)]));
                    ui.separator();
                }
                ui.label(format!("{} · {}", img.format, human_size(img.file_size)));
                ui.separator();
                ui.label(format!("{} ms", img.load_time.as_millis()));
                if img.truncated {
                    ui.separator();
                    ui.colored_label(WARN_COLOR, self.i18n.tr("warn-truncated"));
                }
            }
            if self.pending.is_some() {
                ui.separator();
                ui.label(self.i18n.tr("loading"));
            }
            for w in &self.warnings {
                ui.separator();
                ui.colored_label(WARN_COLOR, w);
            }
        });
    }

    fn image_view(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let area = ui.max_rect();
        self.image_area = area;
        let response = ui.allocate_rect(area, Sense::click_and_drag());
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0.0, BACKGROUND);

        if response.double_clicked() {
            actions.push(Action::ToggleFullscreen);
        }

        let Some(size) = self.image_size() else {
            let text = self
                .error
                .clone()
                .unwrap_or_else(|| self.i18n.tr("empty-hint"));
            painter.text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(16.0),
                Color32::from_gray(160),
            );
            return;
        };
        let mode = self.settings.display_mode;

        // 左ドラッグでスクロール。
        if response.dragged_by(egui::PointerButton::Primary) {
            self.view.pan += response.drag_delta();
        }
        // Ctrl+ホイール（とタッチパッドのピンチ）で拡大縮小、ホイールだけなら前後のファイル。
        if response.hovered() {
            let (zoom, pointer, wheel) = ui.input(|i| {
                // Ctrl（macOSではCmd）付きのホイールは zoom_delta に入るので、ここでは除く。
                let mut lines = 0.0;
                let mut points = 0.0;
                for e in &i.events {
                    if let egui::Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } = e
                        && !modifiers.command
                        && !modifiers.ctrl
                    {
                        match unit {
                            egui::MouseWheelUnit::Point => points += delta.y,
                            _ => lines += delta.y,
                        }
                    }
                }
                (i.zoom_delta(), i.pointer.hover_pos(), (lines, points))
            });
            if zoom != 1.0 {
                let anchor = pointer.map(|p| p - area.center()).unwrap_or_default();
                let scale = self.view.scale(size, area.size(), mode);
                self.view.zoom_to(scale * zoom, anchor, size, area, mode);
            } else {
                let (lines, points) = wheel;
                // マウスのホイールは1段ごと、タッチパッドの細かいスクロールはためてから送る。
                self.wheel_accum += points + lines * WHEEL_STEP;
                if self.wheel_accum >= WHEEL_STEP {
                    self.wheel_accum = 0.0;
                    actions.push(Action::Prev);
                } else if self.wheel_accum <= -WHEEL_STEP {
                    self.wheel_accum = 0.0;
                    actions.push(Action::Next);
                }
            }
        }

        let rect = self.view.image_rect(size, area, mode);
        let rect = snap_rect(rect, ui.ctx().pixels_per_point());
        let scale = self.view.scale(size, area.size(), mode) * ui.ctx().pixels_per_point();

        // 透明部分のための市松模様。
        let cells = rect.size() / (CHECKER_CELL * 2.0);
        painter.image(
            self.checker.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(cells.x, cells.y)),
            Color32::WHITE,
        );

        if let Some(img) = &self.image {
            let frame = &img.frames[0];
            let level =
                view::pick_level(scale, img.base_level, img.base_level + frame.textures.len());
            let tex = &frame.textures[level - img.base_level];
            painter.image(
                tex.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        self.draw_toast(ui, &painter, area);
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
            painter.layout_no_wrap(text.clone(), egui::FontId::proportional(14.0), WARN_COLOR);
        let pad = vec2(12.0, 6.0);
        let size = galley.size() + pad * 2.0;
        let bg = Rect::from_center_size(
            pos2(area.center().x, area.top() + 12.0 + size.y / 2.0),
            size,
        );
        painter.rect_filled(bg, 6.0, Color32::from_black_alpha(200));
        painter.galley(bg.min + pad, galley, WARN_COLOR);
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match self.list.current() {
            Some(p) => format!(
                "{} - {}",
                p.file_name().unwrap_or_default().to_string_lossy(),
                app_info::APP_NAME
            ),
            None => app_info::APP_NAME.to_owned(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        let text = self.i18n.tr_args(
            "about-text",
            &[
                ("app", app_info::APP_NAME),
                ("version", app_info::APP_VERSION),
            ],
        );
        egui::Window::new(self.i18n.tr("menu-other-about"))
            .open(&mut self.about_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(text);
                if let Some(p) = &self.settings_path {
                    ui.label(p.display().to_string());
                }
                ui.separator();
                ui.small(self.font_families.join(", "));
            });
    }
}

impl eframe::App for SabiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(p) = self.initial_path.take() {
            self.open_path(&ctx, &p);
        }
        self.poll_loader(&ctx);
        self.advance_animation(&ctx);

        // ファイルのドロップで開く。
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .find(|p| !p.as_os_str().is_empty())
        });
        if let Some(path) = dropped {
            self.open_path(&ctx, &path);
        }

        // 全画面の状態はOS側の操作でも変わるので合わせる。
        if let Some(fs) = ctx.input(|i| i.viewport().fullscreen) {
            self.fullscreen = fs;
        }
        // 全画面・最大化でないときのウィンドウの大きさを覚えておく。
        let (inner, maximized) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().maximized));
        if let (Some(r), false, false) = (inner, self.fullscreen, maximized.unwrap_or(false)) {
            self.settings.window_width = r.width();
            self.settings.window_height = r.height();
        }

        let mut actions = self.keyboard_actions(&ctx);
        let show_bars = !self.fullscreen;

        if show_bars && self.settings.show_menu_bar {
            egui::Panel::top("menu_bar").show(ui, |ui| self.menu_bar(ui, &mut actions));
        }
        if show_bars && self.settings.show_status_bar {
            egui::Panel::bottom("status_bar").show(ui, |ui| self.status_bar(ui));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| self.image_view(ui, &mut actions));
        self.about_window(&ctx);

        for a in actions {
            self.apply(&ctx, a);
        }
        self.update_title(&ctx);
    }

    fn on_exit(&mut self) {
        let Some(path) = &self.settings_path else {
            return;
        };
        let Some(dir) = path.parent() else { return };
        if settings::is_dir_writable(dir)
            && let Err(e) = self.settings.save_to(path)
        {
            eprintln!(
                "{}",
                self.i18n
                    .tr_args("warn-settings-save", &[("reason", &e.to_string())])
            );
        }
    }
}

/// 画面の画素にそろえて、ぼやけを防ぐ。
fn snap_rect(r: Rect, ppp: f32) -> Rect {
    let s = |v: f32| (v * ppp).round() / ppp;
    Rect::from_min_max(pos2(s(r.min.x), s(r.min.y)), pos2(s(r.max.x), s(r.max.y)))
}

fn human_size(bytes: u64) -> String {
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

    #[test]
    fn human_sizes() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }
}
