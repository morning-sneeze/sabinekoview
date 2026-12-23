//! 表示用の拡大縮小を別スレッドで行う。新しい依頼が来たら、古い依頼は飛ばす。

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{ColorImage, TextureHandle, TextureOptions};
use image::RgbaImage;

use crate::resample::{self, Params};
use crate::svg::Drawing;

/// 拡大縮小の元になるもの。
#[derive(Clone)]
pub enum Source {
    Pixels(Arc<RgbaImage>),
    /// SVG は、表示する大きさで描き直す。
    Drawing(Arc<Drawing>),
}

impl Source {
    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Pixels(image) => image.dimensions(),
            Self::Drawing(drawing) => drawing.dimensions(),
        }
    }

    /// 表示する大きさの画素を作る。
    pub fn scale(&self, params: &Params) -> RgbaImage {
        match self {
            Self::Pixels(image) => resample::resize(image, params),
            Self::Drawing(drawing) => drawing.scale(params),
        }
    }

    pub fn is_drawing(&self) -> bool {
        matches!(self, Self::Drawing(_))
    }
}

/// どの画像を、どの条件で拡大縮小したか。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ScaleKey {
    pub path: PathBuf,
    /// 編集した画像の、どの段階のものか（ファイルのままなら 0）。
    pub version: u64,
    pub params: Params,
}

pub struct Job {
    pub key: ScaleKey,
    pub source: Source,
}

pub struct Scaled {
    pub key: ScaleKey,
    pub texture: TextureHandle,
}

/// 拡大縮小して、テクスチャにする。
pub fn run(ctx: &egui::Context, source: &Source, key: ScaleKey) -> Scaled {
    upload(ctx, &source.scale(&key.params), key)
}

/// 拡大縮小した画素をテクスチャにする。
pub fn upload(ctx: &egui::Context, out: &RgbaImage, key: ScaleKey) -> Scaled {
    let size = [out.width() as usize, out.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, out.as_raw());
    // 画面の画素と1対1で描くので、補間はしない。
    let texture = ctx.load_texture("scaled", color, TextureOptions::NEAREST);
    Scaled { key, texture }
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
                    if res_tx.send(run(&ctx, &job.source, job.key)).is_err() {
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
