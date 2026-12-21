//! 表示用の拡大縮小を別スレッドで行う。新しい依頼が来たら、古い依頼は飛ばす。

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{ColorImage, TextureHandle, TextureOptions};
use image::RgbaImage;

use crate::resample::{self, Params};

/// どの画像を、どの条件で拡大縮小したか。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ScaleKey {
    pub path: PathBuf,
    pub params: Params,
}

pub struct Job {
    pub key: ScaleKey,
    pub source: Arc<RgbaImage>,
}

pub struct Scaled {
    pub key: ScaleKey,
    pub texture: TextureHandle,
}

pub struct Scaler {
    tx: Sender<Job>,
    pub rx: Receiver<Scaled>,
}

impl Scaler {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, job_rx) = channel::<Job>();
        let (res_tx, rx) = channel::<Scaled>();
        std::thread::Builder::new()
            .name("scaler".into())
            .spawn(move || {
                while let Ok(mut job) = job_rx.recv() {
                    while let Ok(newer) = job_rx.try_recv() {
                        job = newer;
                    }
                    let out = resample::resize(&job.source, &job.key.params);
                    let size = [out.width() as usize, out.height() as usize];
                    let color = ColorImage::from_rgba_unmultiplied(size, out.as_raw());
                    // 画面の画素と1対1で描くので、補間はしない。
                    let texture = ctx.load_texture("scaled", color, TextureOptions::NEAREST);
                    if res_tx
                        .send(Scaled {
                            key: job.key,
                            texture,
                        })
                        .is_err()
                    {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("failed to spawn scaler thread");
        Self { tx, rx }
    }

    pub fn request(&self, job: Job) {
        let _ = self.tx.send(job);
    }
}
