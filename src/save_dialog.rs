//! 保存のダイアログ：形式ごとの設定、上書きの確認、保存していない変更の確認。

use std::path::PathBuf;

use egui::{Vec2, vec2};

use crate::app::WARN_COLOR;
use crate::dialog;
use crate::file_dialogs::{name_of, take_enter};
use crate::help::Topic;
use crate::i18n::I18n;
use crate::save::{Failure, Format, PngFilter, SaveSettings, Transparency};
use crate::settings_dialog::{row, steady, with_hint};

const WIDTH: f32 = 450.0;
/// 形式ごとの設定の高さ。形式を替えても、画面の大きさを変えない。
const OPTIONS_HEIGHT: f32 = 170.0;
const SPACING: f32 = 8.0;
const BUTTON_SIZE: Vec2 = vec2(72.0, 0.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Open,
    Close,
    Go,
}

/// 保存の設定の画面。
pub struct SaveDialog {
    pub draft: SaveSettings,
    pub format: Format,
    /// 上書きするファイル。None なら、このあとで保存する場所を選ぶ。
    pub overwrite: Option<PathBuf>,
    /// 画像に透明な部分がある。
    pub has_alpha: bool,
    /// 画像についての注意（翻訳のキー）。
    pub notes: Vec<&'static str>,
}

impl SaveDialog {
    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n) -> Outcome {
        let t = |k: &str| i18n.tr(k);
        let title = match self.overwrite {
            Some(_) => "save-title",
            None => "save-as-title",
        };
        let mut outcome = Outcome::Open;
        let open = dialog::show(ctx, i18n, t(title), Some(Topic::Save), |ui| {
            ui.set_width(WIDTH);
            if let Some(path) = &self.overwrite {
                let name = name_of(path);
                ui.label(i18n.tr_args("save-overwrite-text", &[("name", &name)]));
            }
            row(ui, &t("save-format"), |ui| {
                ui.add_enabled_ui(self.overwrite.is_none(), |ui| {
                    for f in Format::ALL {
                        ui.selectable_value(&mut self.format, f, f.label());
                    }
                });
            });
            ui.separator();
            let width = ui.available_width();
            ui.allocate_ui(vec2(width, OPTIONS_HEIGHT), |ui| {
                ui.set_min_size(vec2(width, OPTIONS_HEIGHT));
                self.format_options(ui, i18n);
            });
            ui.separator();
            let d = &mut self.draft;
            with_hint(ui, &t("save-keep-metadata-note"), |ui| {
                ui.checkbox(&mut d.keep_metadata, t("save-keep-metadata"));
            });
            ui.checkbox(&mut d.keep_time, t("save-keep-time"));
            for note in &self.notes {
                ui.colored_label(WARN_COLOR, t(note));
            }
            ui.add_space(SPACING);
            ui.horizontal(|ui| {
                let act = match self.overwrite {
                    Some(_) => "save-overwrite",
                    None => "save-choose-place",
                };
                if button(ui, &t(act), "Enter") {
                    outcome = Outcome::Go;
                }
                if button(ui, &t("button-cancel"), "Esc") {
                    outcome = Outcome::Close;
                }
            });
        });
        if outcome == Outcome::Open && take_enter(ctx) {
            outcome = Outcome::Go;
        }
        if open { outcome } else { Outcome::Close }
    }

    fn format_options(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        let t = |k: &str| i18n.tr(k);
        let d = &mut self.draft;
        match self.format {
            Format::Bmp => {
                with_hint(ui, &t("save-bmp-top-down-note"), |ui| {
                    ui.checkbox(&mut d.bmp_top_down, t("save-bmp-top-down"));
                });
            }
            Format::Gif => {
                ui.label(t("save-gif-note"));
                with_hint(ui, &t("save-gif-dither-note"), |ui| {
                    ui.checkbox(&mut d.gif_dither, t("save-gif-dither"));
                });
            }
            Format::Jpeg => {
                with_hint(ui, &t("save-jpeg-quality-note"), |ui| {
                    row(ui, &t("save-jpeg-quality"), |ui| {
                        steady(ui, "100", egui::Slider::new(&mut d.jpeg_quality, 1..=100));
                    });
                });
                with_hint(ui, &t("save-jpeg-subsampling-note"), |ui| {
                    row(ui, &t("save-jpeg-subsampling"), |ui| {
                        ui.radio_value(&mut d.jpeg_subsampling, false, "4:4:4");
                        ui.radio_value(&mut d.jpeg_subsampling, true, "4:2:0");
                    });
                });
                with_hint(ui, &t("save-jpeg-progressive-note"), |ui| {
                    ui.checkbox(&mut d.jpeg_progressive, t("save-jpeg-progressive"));
                });
            }
            Format::Png => {
                with_hint(ui, &t("save-png-level-note"), |ui| {
                    row(ui, &t("save-png-level"), |ui| {
                        ui.add(egui::Slider::new(&mut d.png_level, 0..=9));
                    });
                });
                with_hint(ui, &t("save-png-filter-note"), |ui| {
                    row(ui, &t("save-png-filter"), |ui| {
                        egui::ComboBox::from_id_salt("png-filter")
                            .selected_text(t(filter_key(d.png_filter)))
                            .show_ui(ui, |ui| {
                                for f in PngFilter::ALL {
                                    ui.selectable_value(&mut d.png_filter, f, t(filter_key(f)));
                                }
                            });
                    });
                });
            }
            Format::Webp => {
                // 画質を選ぶ保存は、純Rust のエンコーダーが出たら、ここに足す。
                row(ui, &t("save-webp-mode"), |ui| {
                    let _ = ui.radio(true, t("save-webp-lossless"));
                });
            }
        }
        ui.add_space(SPACING);
        if self.format.has_alpha() {
            row(ui, &t("save-alpha"), |ui| {
                ui.vertical(|ui| {
                    for (value, key) in Transparency::ALL {
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut d.transparency, value, t(key));
                            let color = match value {
                                Transparency::Keep => return,
                                Transparency::Fill => &mut d.fill_color,
                                Transparency::Color => &mut d.transparent_color,
                            };
                            ui.color_edit_button_srgb(color);
                        });
                    }
                });
            });
        } else if self.has_alpha {
            row(ui, &t("save-fill-color"), |ui| {
                ui.color_edit_button_srgb(&mut d.fill_color);
            });
        }
    }
}

fn filter_key(filter: PngFilter) -> &'static str {
    match filter {
        PngFilter::Auto => "save-png-filter-auto",
        PngFilter::None => "save-png-filter-none",
        PngFilter::Sub => "save-png-filter-sub",
        PngFilter::Up => "save-png-filter-up",
        PngFilter::Average => "save-png-filter-average",
        PngFilter::Paeth => "save-png-filter-paeth",
    }
}

/// 上書きの前の確認。
pub struct ConfirmSave {
    pub path: PathBuf,
    /// 今あるファイルの大きさと日時。
    pub detail: String,
    pub notes: Vec<&'static str>,
    pub dont_ask: bool,
    /// 保存する場所を選ぶ画面で、このファイルを選んだ（「上書き保存」なら false）。
    pub picked: bool,
}

impl ConfirmSave {
    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n) -> Outcome {
        let t = |k: &str| i18n.tr(k);
        let mut outcome = Outcome::Open;
        let mut enter_checks = false;
        let open = dialog::show(ctx, i18n, t("save-confirm-title"), None, |ui| {
            ui.set_max_width(WIDTH);
            let name = name_of(&self.path);
            let text = match self.picked {
                true => "save-confirm-picked",
                false => "save-confirm-text",
            };
            ui.label(i18n.tr_args(text, &[("name", &name)]));
            ui.weak(&self.detail);
            for note in &self.notes {
                ui.colored_label(WARN_COLOR, t(note));
            }
            if !self.picked {
                ui.add_space(SPACING / 2.0);
                let check = ui.checkbox(&mut self.dont_ask, t("confirm-dont-ask"));
                enter_checks = check.has_focus();
            }
            ui.add_space(SPACING);
            ui.horizontal(|ui| {
                // 選ぶ画面で押した Enter で、続けて上書きしてしまわないようにする。
                let (go, no, no_key) = match self.picked {
                    true => ("", "save-choose-again", "Enter / Esc"),
                    false => ("Enter", "button-cancel", "Esc"),
                };
                if button(ui, &t("save-overwrite"), go) {
                    outcome = Outcome::Go;
                }
                if button(ui, &t(no), no_key) {
                    outcome = Outcome::Close;
                }
            });
        });
        if outcome == Outcome::Open && !enter_checks && take_enter(ctx) {
            outcome = match self.picked {
                true => Outcome::Close,
                false => Outcome::Go,
            };
        }
        if open { outcome } else { Outcome::Close }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsavedOutcome {
    Open,
    Cancel,
    Save,
    Discard,
}

/// 保存していない変更があるまま、画像から離れようとしたときの確認。
#[derive(Default)]
pub struct Unsaved {
    /// 上書きで保存できるなら、そのファイル。
    pub overwrite: Option<PathBuf>,
    pub name: String,
    pub dont_ask: bool,
}

impl Unsaved {
    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n) -> UnsavedOutcome {
        let t = |k: &str| i18n.tr(k);
        let mut outcome = UnsavedOutcome::Open;
        let mut enter_checks = false;
        let open = dialog::show(ctx, i18n, t("unsaved-title"), None, |ui| {
            ui.set_max_width(WIDTH);
            ui.label(i18n.tr_args("unsaved-text", &[("name", &self.name)]));
            ui.label(t(match self.overwrite {
                Some(_) => "unsaved-overwrite-note",
                None => "unsaved-save-as-note",
            }));
            ui.add_space(SPACING / 2.0);
            let check = ui.checkbox(&mut self.dont_ask, t("unsaved-dont-ask"));
            enter_checks = check.has_focus();
            ui.add_space(SPACING);
            ui.horizontal(|ui| {
                let save = match self.overwrite {
                    Some(_) => "unsaved-overwrite",
                    None => "unsaved-save-as",
                };
                if button(ui, &t(save), "Enter") {
                    outcome = UnsavedOutcome::Save;
                }
                if button(ui, &t("unsaved-discard"), "") {
                    outcome = UnsavedOutcome::Discard;
                }
                if button(ui, &t("button-cancel"), "Esc") {
                    outcome = UnsavedOutcome::Cancel;
                }
            });
        });
        if outcome == UnsavedOutcome::Open && !enter_checks && take_enter(ctx) {
            outcome = UnsavedOutcome::Save;
        }
        if open {
            outcome
        } else {
            UnsavedOutcome::Cancel
        }
    }
}

/// ダイアログの下に並べるボタン。`key` は、同じことをする決まったキー。
pub fn button(ui: &mut egui::Ui, text: &str, key: &str) -> bool {
    let button = egui::Button::new(text).min_size(BUTTON_SIZE);
    ui.add(button.shortcut_text(key)).clicked()
}

pub fn failure_text(i18n: &I18n, failure: &Failure) -> String {
    match failure {
        Failure::TooLarge(format, max) => {
            let args = [("format", format.label()), ("max", &max.to_string())];
            i18n.tr_args("save-error-too-large", &args)
        }
        Failure::ReadOnly => i18n.tr("save-error-read-only"),
        Failure::Other(reason) => i18n.tr_args("save-error", &[("reason", reason)]),
    }
}
