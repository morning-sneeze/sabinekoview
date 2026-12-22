// リリース版のWindowsではコンソールの窓を出さない。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod anim_stream;
mod app;
mod app_info;
mod color;
mod decode;
mod file_list;
mod fonts;
mod i18n;
mod integrity;
mod loader;
mod resample;
mod scaler;
mod settings;
mod view;
mod webp_anim;
mod window_pos;

use std::path::PathBuf;

use settings::Settings;

fn main() -> eframe::Result {
    install_error_log();

    // 設定は実行ファイルと同じフォルダ（ポータブル運用）。
    let settings_path = settings::settings_path();
    let mut warnings = Vec::new();
    let settings = match &settings_path {
        Some(path) => {
            let (s, err) = Settings::load_from(&settings::load_path(path));
            if let Some(e) = err {
                warnings.push(format!("broken:{e}"));
            }
            if let Some(dir) = path.parent()
                && !settings::is_dir_writable(dir)
            {
                warnings.push(format!("readonly:{}", dir.display()));
            }
            s
        }
        None => Settings::default(),
    };

    // 最初の引数をファイル（またはフォルダー）として開く。/ で始まるオプションは段階6で扱う。
    let initial_path = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .find(|p| !p.to_string_lossy().starts_with('/') || p.exists());

    // ウィンドウとGPUの準備を待つ間に、フォントと最初の画像を読み始める。
    let startup = app::Startup::begin(&settings, initial_path.as_deref());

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
    let position = if has_pos && !settings.center_window {
        window_pos::restore(Some(saved))
    } else {
        window_pos::center(saved)
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(app_info::APP_NAME)
        .with_app_id(app_info::APP_ID)
        .with_inner_size([settings.window_width, settings.window_height])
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
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut options = eframe::NativeOptions {
        viewport,
        centered: position.is_none(),
        ..Default::default()
    };

    // Windows では DirectX 12 だけを使う。既定では Vulkan と OpenGL も調べるので、その分起動が遅れる。
    // 動かない環境のために、環境変数 WGPU_BACKEND で変えられるようにしておく。
    #[cfg(windows)]
    if std::env::var_os("WGPU_BACKEND").is_none()
        && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
    {
        setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
    }

    let result = eframe::run_native(
        app_info::APP_ID,
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::SabiApp::new(
                cc,
                settings,
                settings_path,
                warnings,
                initial_path,
                startup,
            )))
        }),
    );
    if let Err(e) = &result {
        write_error_log(&format!("起動できませんでした / failed to start: {e}"));
    }
    result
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
