// リリース版のWindowsではコンソールの窓を出さない。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod anim_history;
mod anim_stream;
mod app;
mod app_info;
mod apps;
mod apps_dialog;
mod archive;
mod assoc;
mod bookmarks;
mod color;
mod command;
mod decode;
mod drop_zone;
mod exif_info;
mod file_dialogs;
mod file_list;
mod file_ops;
// Linux では使わないが、計算の部分のテストはどちらでも行う。
#[cfg_attr(not(windows), allow(dead_code))]
mod first_paint;
mod folder_nav;
mod folder_watch;
mod fonts;
mod gpu;
mod history;
mod i18n;
mod input_dialog;
mod integrity;
mod jump;
mod jxl;
mod keymap;
mod loader;
mod manga;
mod mouse;
mod os_input;
mod os_open;
mod pick;
mod raise;
mod resample;
mod scaler;
mod scrollbar;
mod settings;
mod settings_dialog;
#[cfg(windows)]
mod shell_ops;
mod single_instance;
mod slide;
mod sound;
mod source;
mod svg;
mod thumbs;
mod toolbar;
mod touch;
#[cfg(not(windows))]
mod trash;
mod view;
mod view_order;
mod webp_anim;
mod window_pos;

use std::path::PathBuf;

use settings::Settings;

fn main() -> eframe::Result {
    install_error_log();
    // GPU の準備は一番時間がかかるので、最初に始める。
    #[cfg(windows)]
    let warm_up = gpu::uses_default_backend().then(gpu::warm_up);

    // 設定は実行ファイルと同じフォルダ（ポータブル運用）。
    let settings_path = settings::settings_path();
    let mut warnings = Vec::new();
    let settings = match &settings_path {
        Some(path) => {
            let (s, err) = Settings::load_from(&settings::load_path(path));
            if let Some(e) = err {
                warnings.push(format!("broken:{e}"));
            }
            s
        }
        None => Settings::default(),
    };

    // 最初の引数をファイル（またはフォルダー）として開く。/ で始まるほかのオプションは段階6で扱う。
    let has_option = |name: &str| std::env::args_os().skip(1).any(|a| a == name);
    let from_clipboard = has_option(source::OPTION_CLIPBOARD);
    let given_path = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .find(|p| !p.to_string_lossy().starts_with('/') || p.exists() || source::is_on_disk(p))
        // 隣や親のフォルダーをたどれるよう、完全なパスにする。
        .map(|p| std::path::absolute(&p).unwrap_or(p))
        .filter(|_| !from_clipboard);
    let handover = single_instance::Handover {
        path: given_path.clone(),
        foreground: view_order::foreground_window(),
    };

    // 多重起動を許可しないときは、動いているウィンドウに渡して終わる。
    let mut inbox = None;
    if !settings.allow_multiple
        && !has_option(source::OPTION_NEW_WINDOW)
        && let Some(dir) = settings_path.as_deref().and_then(|p| p.parent())
    {
        match single_instance::start(dir, &handover) {
            single_instance::Start::HandedOver => exit_now(),
            single_instance::Start::Run(i) => inbox = i,
        }
    }

    // 指定が無ければ、前回終わったときのファイルを開く（設定したときだけ）。
    let initial_path = if from_clipboard {
        let locale = sys_locale::get_locale();
        let language = i18n::Language::resolve(settings.language, locale.as_deref());
        let name = i18n::I18n::new(language).tr("clipboard-image");
        Some(source::clipboard_path(&name))
    } else {
        given_path.or_else(|| {
            let last = settings.last_file.as_deref();
            last.filter(|_| settings.open_last_file)
                .and_then(history::existing)
        })
    };

    // ウィンドウとGPUの準備を待つ間に、フォントと最初の画像を読み始める。
    // Windows では、GPU の準備ができる前に OS の機能で仮の表示をする。
    // 開く画像が無くても、ウィンドウだけは先に出す。
    #[cfg(windows)]
    let first_paint =
        gpu::uses_default_backend().then(|| first_paint::FirstPaint::start(&settings));
    #[cfg(not(windows))]
    let first_paint = None;
    #[cfg(windows)]
    let show_early = first_paint.as_ref().map(|f| f.show_early());
    let settings_dir = settings_path.as_deref().and_then(|p| p.parent());
    let startup = app::Startup::begin(
        &settings,
        settings_dir,
        initial_path.as_deref(),
        first_paint,
    );

    // 前回の位置に置く（画面の外なら中に収める）。中央に置く設定か、まだ位置が無ければ、
    // 作業領域（タスクバーを除いた広さ）の中央に置く。前回の位置があれば、そのモニターを使う。
    let saved = window_pos::Saved {
        pos: egui::pos2(
            settings.window_x.unwrap_or(0.0),
            settings.window_y.unwrap_or(0.0),
        ),
        outer: egui::vec2(
            settings.window_outer_width.max(settings.window_width),
            settings.window_outer_height.max(settings.window_height),
        ),
        scale: settings.window_scale,
    };
    let has_pos = settings.window_x.is_some() && settings.window_y.is_some();
    let (position, inner_size) = if settings.start_custom {
        // 指定した位置と大きさ（シート No.132）。画面の外なら中に収める。
        let inner =
            egui::vec2(settings.start_width, settings.start_height).max(egui::vec2(200.0, 150.0));
        let frame = (saved.outer - egui::vec2(settings.window_width, settings.window_height))
            .max(egui::Vec2::ZERO);
        let custom = window_pos::Saved {
            pos: egui::pos2(settings.start_x, settings.start_y),
            outer: inner + frame,
            scale: settings.window_scale,
        };
        (window_pos::restore(Some(custom)), inner)
    } else if has_pos && !settings.center_window {
        (
            window_pos::restore(Some(saved)),
            egui::vec2(settings.window_width, settings.window_height),
        )
    } else {
        (
            window_pos::center(saved),
            egui::vec2(settings.window_width, settings.window_height),
        )
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(app_info::APP_NAME)
        .with_app_id(app_info::APP_ID)
        .with_icon(window_icon())
        .with_inner_size(inner_size)
        .with_min_inner_size([200.0, 150.0])
        .with_drag_and_drop(true)
        .with_decorations(settings.show_caption);
    if settings.always_on_top {
        viewport = viewport.with_always_on_top();
    }
    if let Some(p) = position {
        viewport = viewport.with_position(p);
    }
    if settings.restore_window_state {
        // 全画面は最初のフレームで app 側から頼む（app.rs の fullscreen_on_start）。
        viewport = viewport.with_maximized(settings.window_maximized);
    }
    let mut options = eframe::NativeOptions {
        viewport,
        centered: position.is_none(),
        // 任せると、Shift+Delete や Ctrl+C などがキーとして届かず、割り当てが効かない。
        // 文字の入力欄などのための切り取りや貼り付けは、`os_input::clipboard` で補う。
        clipboard_shortcuts: false,
        ..Default::default()
    };

    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        gpu::configure(setup);
        #[cfg(windows)]
        if let Some(show) = show_early {
            setup.display_handle = Some(Box::new(show));
        }
    }

    os_input::install(&mut options);

    let result = eframe::run_native(
        app_info::APP_ID,
        options,
        Box::new(move |cc| {
            #[cfg(windows)]
            drop(warm_up);
            #[cfg(all(windows, target_env = "msvc"))]
            first_paint::set_window_icon();
            Ok(Box::new(app::SabiApp::new(
                cc,
                settings,
                settings_path,
                warnings,
                initial_path,
                startup,
                app::Origin { handover, inbox },
            )))
        }),
    );
    if let Err(e) = &result {
        write_error_log(&format!("起動できませんでした / failed to start: {e}"));
    }
    result
}

/// ウィンドウを出す前に終わる。
fn exit_now() -> ! {
    // Windows では、裏で GPU の準備をしている途中かもしれない。普通に終わると後片付けがそれと
    // ぶつかることがあるので、すぐに終わらせる。
    #[cfg(windows)]
    // SAFETY: 自分のプロセスを終わらせるだけ。書きかけのファイルは無い。
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    std::process::exit(0)
}

const ICON: &[u8] = include_bytes!("../assets/icon.ico");

/// ウィンドウとタスクバーのアイコン（icon.ico に入っている一番大きい絵）。
/// Windows（MSVC）では空を返し、ウィンドウができてから first_paint::set_window_icon で付ける。
/// eframe に渡すと一番大きい絵を縮めて使うので、小さい大きさ用の絵（ひげの無い16ドットなど）が出ない。
fn window_icon() -> egui::IconData {
    if cfg!(all(windows, target_env = "msvc")) {
        return egui::IconData::default();
    }
    icon_from_ico(ICON).unwrap_or_default()
}

/// .ico の最後の絵（256×256 の PNG）を取り出す。
fn icon_from_ico(ico: &[u8]) -> Option<egui::IconData> {
    let count = usize::from(u16::from_le_bytes(ico.get(4..6)?.try_into().ok()?));
    let entry = 6 + 16 * count.checked_sub(1)?;
    let offset = u32::from_le_bytes(ico.get(entry + 12..entry + 16)?.try_into().ok()?);
    let png = ico.get(offset as usize..)?;
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    Some(egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}

/// エラーを書き出すファイル（実行ファイルと同じフォルダ）。
/// ファイルマネージャーから起動して何も表示されないときに、原因を確かめられるようにする。
fn error_log_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(
        exe.parent()?
            .join(format!("{}-error.log", app_info::APP_ID)),
    )
}

fn write_error_log(message: &str) {
    use std::io::Write;
    eprintln!("{message}");
    let Some(path) = error_log_path() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(
            f,
            "[{} {}] {message}",
            app_info::APP_NAME,
            app_info::APP_VERSION
        );
    }
}

/// パニックしたときも、その内容をエラーのファイルに残す。
fn install_error_log() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write_error_log(&format!("panic: {info}"));
        default_hook(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_is_readable() {
        let icon = icon_from_ico(ICON).unwrap();
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}
