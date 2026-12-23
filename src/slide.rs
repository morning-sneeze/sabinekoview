//! 自動スライド：決まった時間ごとに、次のファイルに進む（シート No.82）。

use std::path::PathBuf;

use egui::Vec2;
use serde::{Deserialize, Serialize};

use crate::i18n::I18n;

/// 自動スライドの設定。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlideSettings {
    /// 始めるときに全画面にし、止めたら戻す。
    pub fullscreen: bool,
    /// ランダムに並べ、止めたら戻す。
    pub random: bool,
    /// 終わりに着いたら、最初からくり返す。
    pub repeat: bool,
    /// 次のフォルダーも表示する。
    pub next_folder: bool,
    /// 始めたフォルダーと、その下だけにする。
    pub only_below: bool,
    pub seconds: f32,
}

impl Default for SlideSettings {
    fn default() -> Self {
        Self {
            fullscreen: true,
            random: false,
            repeat: true,
            next_folder: false,
            only_below: true,
            seconds: 5.0,
        }
    }
}

impl SlideSettings {
    /// 1枚を出しておく時間（秒）。設定ファイルを直に書き換えたときも、速くなりすぎないようにする。
    fn interval(&self) -> f64 {
        if self.seconds.is_finite() {
            self.seconds.clamp(0.1, 86400.0) as f64
        } else {
            5.0
        }
    }
}

/// 動いている自動スライド。
#[derive(Debug)]
pub struct Slide {
    /// 始めたフォルダー。
    pub root: PathBuf,
    /// 始めるときに全画面にした。
    pub entered_fullscreen: bool,
    pub random: bool,
    /// 次のフォルダーを探している。
    pub searching: bool,
    /// 次に進む時刻（egui の時計で秒）。画像を待っている間は None。
    next_at: Option<f64>,
}

impl Slide {
    pub fn new(root: PathBuf, entered_fullscreen: bool, random: bool) -> Self {
        Self {
            root,
            entered_fullscreen,
            random,
            searching: false,
            next_at: None,
        }
    }

    /// 今の画像を出してからの時間を、数え直す。
    pub fn restart(&mut self) {
        self.next_at = None;
    }

    /// 次に進むまでの残りの時間（秒）。0 なら進むときで、次の画像の分は数え直しになる。
    pub fn wait(&mut self, now: f64, settings: &SlideSettings) -> f64 {
        let at = *self.next_at.get_or_insert(now + settings.interval());
        let left = (at - now).max(0.0);
        if left == 0.0 {
            self.next_at = None;
        }
        left
    }
}

pub enum Outcome {
    Open,
    Close,
    Start,
}

/// 始める前のダイアログ。
pub fn show_dialog(ctx: &egui::Context, i18n: &I18n, draft: &mut SlideSettings) -> Outcome {
    let t = |k: &str| i18n.tr(k);
    let mut open = true;
    let mut start = false;
    let mut cancel = false;
    egui::Window::new(t("slide-title"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .auto_sized()
        .frame(crate::app::dialog_frame(ctx))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.checkbox(&mut draft.fullscreen, t("slide-fullscreen"));
            ui.checkbox(&mut draft.random, t("slide-random"));
            ui.checkbox(&mut draft.repeat, t("slide-repeat"));
            ui.checkbox(&mut draft.next_folder, t("slide-next-folder"));
            ui.add_enabled_ui(draft.next_folder, |ui| {
                ui.indent("slide-folder", |ui| {
                    ui.checkbox(&mut draft.only_below, t("slide-only-below"));
                });
            });
            ui.horizontal(|ui| {
                ui.label(t("slide-seconds"));
                ui.add(
                    egui::DragValue::new(&mut draft.seconds)
                        .range(0.1..=86400.0)
                        .speed(0.1)
                        .max_decimals(1)
                        .suffix(t("slide-seconds-unit")),
                );
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let button = |key: &str| egui::Button::new(t(key)).min_size(egui::vec2(72.0, 0.0));
                start = ui.add(button("slide-start")).clicked();
                cancel = ui.add(button("button-cancel")).clicked();
            });
        });
    start |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
    if start {
        Outcome::Start
    } else if cancel || !open {
        Outcome::Close
    } else {
        Outcome::Open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_interval_and_starts_over() {
        let mut s = SlideSettings {
            seconds: 2.0,
            ..Default::default()
        };
        let mut slide = Slide::new(PathBuf::new(), false, false);
        assert_eq!(slide.wait(10.0, &s), 2.0);
        assert_eq!(slide.wait(11.5, &s), 0.5);
        assert_eq!(slide.wait(12.1, &s), 0.0);
        assert_eq!(slide.wait(12.2, &s), 2.0);
        slide.restart();
        assert_eq!(slide.wait(13.0, &s), 2.0);
        // おかしな値でも止まらない。
        for seconds in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            s.seconds = seconds;
            slide.restart();
            assert!(slide.wait(20.0, &s) >= 0.1);
        }
    }
}
