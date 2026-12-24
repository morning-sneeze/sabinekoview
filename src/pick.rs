//! OS の標準の「開く」と、フォルダーを選ぶ画面（シート No.35）。
//! Windows は IFileDialog、Linux は xdg-desktop-portal（無ければ zenity）が出す。

#[cfg(windows)]
mod save_windows;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use crate::archive::ARCHIVE_EXTENSIONS;
use crate::file_list::IMAGE_EXTENSIONS;
use crate::i18n::I18n;
use crate::save::Format;
use crate::settings_transfer;

/// 保存する場所を選ぶ画面で、今あるファイルを選んだときの確認を、OS がするか。
/// しないときは、アプリが確かめる。
pub const OS_CONFIRMS_OVERWRITE: bool = cfg!(not(windows));

/// 何を選ぶか。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// 表示するファイル。
    Open,
    /// 移動・コピーする先のフォルダー。
    Destination,
    /// 登録するアプリ。
    Program,
    /// 画像を保存するファイル。はじめに入れておく名前と、形式。
    Save {
        name: String,
        format: Format,
    },
    /// 設定を書き出すファイル（`bookmarks` は、しおりも書き出すか）と、読み込むファイル。
    ExportSettings {
        bookmarks: bool,
    },
    ImportSettings,
}

/// 出している画面。別のスレッドで待つので、その間も表示は止まらない。
pub struct Picker {
    pub purpose: Purpose,
    rx: Receiver<Option<PathBuf>>,
}

impl Picker {
    /// 画面を出す。`start` は、最初に見せるフォルダー。
    pub fn start(
        frame: &eframe::Frame,
        ctx: &egui::Context,
        i18n: &I18n,
        purpose: Purpose,
        start: Option<PathBuf>,
    ) -> Self {
        #[cfg(windows)]
        let request = match &purpose {
            Purpose::Save { name, format } => Some(save_windows::Request {
                owner: crate::app::files::owner_window(frame),
                title: i18n.tr("save-as-title"),
                name: name.clone(),
                folder: start.clone(),
                filters: std::iter::once(format)
                    .chain(Format::ALL.iter().filter(|f| *f != format))
                    .map(|f| (f.label().to_owned(), both_cases(f.extensions())))
                    .collect(),
            }),
            _ => None,
        };
        let mut dialog = rfd::FileDialog::new().set_parent(frame);
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        let title = match &purpose {
            Purpose::Open => {
                dialog = dialog
                    .add_filter(i18n.tr("open-filter-images"), &extensions())
                    .add_filter(i18n.tr("open-filter-all"), &["*"]);
                "open-title"
            }
            Purpose::Destination => "transfer-browse-title",
            Purpose::Program => {
                if cfg!(windows) {
                    dialog = dialog
                        .add_filter(
                            i18n.tr("open-filter-programs"),
                            &["exe", "com", "bat", "cmd"],
                        )
                        .add_filter(i18n.tr("open-filter-all"), &["*"]);
                }
                "apps-browse-title"
            }
            Purpose::Save { name, format } => {
                // 選んだ形式を先頭に。ほかの形式の拡張子を付けてもよい。
                dialog = dialog
                    .set_file_name(name)
                    .add_filter(format.label(), &both_cases(format.extensions()));
                for f in Format::ALL.iter().filter(|f| *f != format) {
                    dialog = dialog.add_filter(f.label(), &both_cases(f.extensions()));
                }
                "save-as-title"
            }
            Purpose::ExportSettings { .. } | Purpose::ImportSettings => {
                dialog = dialog.add_filter(i18n.tr("open-filter-settings"), &["toml"]);
                if purpose != Purpose::ImportSettings {
                    dialog = dialog.set_file_name(settings_transfer::file_name());
                    "settings-export-title"
                } else {
                    dialog = dialog.add_filter(i18n.tr("open-filter-all"), &["*"]);
                    "settings-import-title"
                }
            }
        };
        let dialog = dialog.set_title(i18n.tr(title));
        let (tx, rx) = channel();
        let (ctx, what) = (ctx.clone(), purpose.clone());
        std::thread::spawn(move || {
            // 出せなかったときは、下の rfd の画面にする。
            #[cfg(windows)]
            if let Some(Ok(picked)) = request.as_ref().map(save_windows::choose) {
                crate::work_dir::leave();
                let _ = tx.send(picked);
                ctx.request_repaint();
                return;
            }
            let picked = match what {
                Purpose::Destination => dialog.pick_folder(),
                Purpose::Save { .. } | Purpose::ExportSettings { .. } => dialog.save_file(),
                Purpose::Open | Purpose::Program | Purpose::ImportSettings => dialog.pick_file(),
            };
            // OS の画面は、選んだ場所を作業フォルダーにすることがある。
            crate::work_dir::leave();
            let _ = tx.send(picked);
            ctx.request_repaint();
        });
        Self { purpose, rx }
    }

    /// 閉じていれば、選んだもの（やめたときは None）。まだ出ていれば None。
    pub fn try_finish(&self) -> Option<Option<PathBuf>> {
        match self.rx.try_recv() {
            Ok(picked) => Some(picked),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

/// 「画像と書庫」として見せる拡張子。
fn extensions() -> Vec<String> {
    both_cases(&[IMAGE_EXTENSIONS, ARCHIVE_EXTENSIONS].concat())
}

/// Linux では大文字と小文字を区別するので、両方を渡す。
fn both_cases(extensions: &[&str]) -> Vec<String> {
    let known = || extensions.iter();
    let lower = known().map(|e| e.to_string());
    if cfg!(windows) {
        return lower.collect();
    }
    let upper = known().map(|e| e.to_uppercase());
    lower.chain(upper).collect()
}
