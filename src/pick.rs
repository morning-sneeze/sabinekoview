//! OS の標準の「開く」と、フォルダーを選ぶ画面（シート No.35）。
//! Windows は IFileDialog、Linux は xdg-desktop-portal（無ければ zenity）が出す。

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use crate::archive::ARCHIVE_EXTENSIONS;
use crate::file_list::IMAGE_EXTENSIONS;
use crate::i18n::I18n;

/// 何を選ぶか。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// 表示するファイル。
    Open,
    /// 移動・コピーする先のフォルダー。
    Destination,
    /// 登録するアプリ。
    Program,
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
        let mut dialog = rfd::FileDialog::new().set_parent(frame);
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        let title = match purpose {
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
        };
        let dialog = dialog.set_title(i18n.tr(title));
        let (tx, rx) = channel();
        let (ctx, folder) = (ctx.clone(), purpose == Purpose::Destination);
        std::thread::spawn(move || {
            let picked = if folder {
                dialog.pick_folder()
            } else {
                dialog.pick_file()
            };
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

/// 「画像と書庫」として見せる拡張子。Linux では大文字と小文字を区別するので、両方を渡す。
fn extensions() -> Vec<String> {
    let known = || IMAGE_EXTENSIONS.iter().chain(ARCHIVE_EXTENSIONS);
    let lower = known().map(|e| e.to_string());
    if cfg!(windows) {
        return lower.collect();
    }
    let upper = known().map(|e| e.to_uppercase());
    lower.chain(upper).collect()
}
