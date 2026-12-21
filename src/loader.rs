//! 画像の読み込み（別スレッド）と、表示用の縮小画像の段の作成。
//! 表示中のファイルを最優先で読み、手が空いたら前後のファイルを先読みする。

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

use egui::{ColorImage, TextureHandle, TextureOptions};
use image::RgbaImage;

use crate::anim_stream::AnimStream;
use crate::decode::{self, Decoded};
use crate::view::RotateOption;

/// 1枚のフレームのテクスチャ。表示用の段（原寸、1/2、1/4 …）を持つ。
pub struct FrameTextures {
    /// textures[0] が段 `LoadedImage::base_level` にあたる。
    pub textures: Vec<TextureHandle>,
    pub delay: Duration,
}

/// 読み込んだ画像。
pub struct LoadedImage {
    pub path: PathBuf,
    /// 表示する向き（回転オプションで回したあと）の大きさ。
    pub width: u32,
    pub height: u32,
    /// 回転オプションで時計回りに回した回数（0〜3）。
    pub quarter_turns: u8,
    /// 元のファイルの形式名。
    pub format: String,
    /// ファイルが途中で切れていて、読めた部分だけを表示している。
    pub truncated: bool,
    /// 表示するフレームのテクスチャ（いつも1枚）。アニメーションでは再生につれて中身を入れ替える。
    pub frames: Vec<FrameTextures>,
    /// 元の画素（拡大縮小エンジンで使う）。アニメーションでは最初のフレーム。
    pub source: Option<Arc<RgbaImage>>,
    /// アニメーションなら、2枚目以降を再生しながら読むスレッド。
    pub stream: Option<AnimStream>,
    /// 今テクスチャに入っているフレームの番号。
    pub shown_frame: usize,
    /// テクスチャを作ったときの条件（アニメーションで中身を入れ替えるときに使う）。
    pub texture_options: TextureOptions,
    /// 原寸がGPUの上限を超える場合は base_level > 0。
    pub base_level: usize,
    pub file_size: u64,
    /// ファイルの更新日時。
    pub modified: Option<SystemTime>,
    /// 元のファイルの1画素あたりのビット数（0 は不明）。
    pub bits_per_pixel: u16,
    /// 透明な部分がある（最初のフレームで判定）。
    pub has_alpha: bool,
    pub load_time: Duration,
}

impl LoadedImage {
    pub fn is_animated(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.total() != Some(1))
    }

    /// 全体のフレーム数（アニメーションで、まだ1周読み終えていなければ None）。
    pub fn frame_count(&self) -> Option<usize> {
        match &self.stream {
            Some(s) => s.total(),
            None => Some(1),
        }
    }

    /// 回す前の、元の画像の大きさ。
    pub fn original_size(&self) -> (u32, u32) {
        if self.quarter_turns % 2 == 1 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

/// 読み込みの条件。変わったら先読みした画像は使えない。
#[derive(Debug, Clone, Copy)]
pub struct LoadOptions {
    pub max_texture_side: usize,
    pub texture_options: TextureOptions,
    pub animate: bool,
    pub rotate: RotateOption,
}

impl LoadOptions {
    /// 同じ見た目の結果になるか（テクスチャの上限は、途中で分かることがあるので比べない）。
    pub fn same_result(&self, other: &LoadOptions) -> bool {
        self.texture_options == other.texture_options
            && self.animate == other.animate
            && self.rotate == other.rotate
    }
}

#[derive(Debug, Clone)]
pub struct Request {
    pub id: u64,
    pub path: PathBuf,
    pub options: LoadOptions,
}

pub struct Response {
    pub id: u64,
    pub path: PathBuf,
    pub prefetch: bool,
    pub options: LoadOptions,
    pub result: Result<LoadedImage, String>,
}

enum Message {
    /// 表示する画像。たまった依頼は最後のものだけ処理する（キーを押し続けたとき用）。
    Current(Request),
    /// 先読み。前の先読みの依頼は置き換える。
    Prefetch(Vec<Request>),
}

pub struct Loader {
    tx: Sender<Message>,
    pub rx: Receiver<Response>,
}

impl Loader {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, msg_rx) = channel::<Message>();
        let (res_tx, rx) = channel::<Response>();
        std::thread::Builder::new()
            .name("image-loader".into())
            .spawn(move || {
                let mut current: Option<Request> = None;
                let mut prefetch: VecDeque<Request> = VecDeque::new();
                loop {
                    // 何もすることがなければ、次の依頼を待つ。
                    if current.is_none() && prefetch.is_empty() {
                        match msg_rx.recv() {
                            Ok(m) => take(m, &mut current, &mut prefetch),
                            Err(_) => break,
                        }
                    }
                    while let Ok(m) = msg_rx.try_recv() {
                        take(m, &mut current, &mut prefetch);
                    }
                    let (req, is_prefetch) = match current.take() {
                        Some(r) => (r, false),
                        None => match prefetch.pop_front() {
                            Some(r) => (r, true),
                            None => continue,
                        },
                    };
                    let result = load(&ctx, &req);
                    let resp = Response {
                        id: req.id,
                        path: req.path,
                        prefetch: is_prefetch,
                        options: req.options,
                        result,
                    };
                    if res_tx.send(resp).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("failed to spawn loader thread");
        Self { tx, rx }
    }

    pub fn request(&self, req: Request) {
        let _ = self.tx.send(Message::Current(req));
    }

    pub fn prefetch(&self, reqs: Vec<Request>) {
        let _ = self.tx.send(Message::Prefetch(reqs));
    }
}

fn take(m: Message, current: &mut Option<Request>, prefetch: &mut VecDeque<Request>) {
    match m {
        Message::Current(r) => *current = Some(r),
        Message::Prefetch(rs) => *prefetch = rs.into(),
    }
}

fn load(ctx: &egui::Context, req: &Request) -> Result<LoadedImage, String> {
    let start = Instant::now();
    let meta = std::fs::metadata(&req.path).ok();
    let file_size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let modified = meta.and_then(|m| m.modified().ok());
    let decoded: Decoded = decode::decode(&req.path, req.options.animate)?;
    let turns = req
        .options
        .rotate
        .quarter_turns(decoded.width(), decoded.height());
    let (width, height) = if turns % 2 == 1 {
        (decoded.height(), decoded.width())
    } else {
        (decoded.width(), decoded.height())
    };
    let name = req.path.to_string_lossy();
    let max = req.options.max_texture_side;
    let has_alpha = decoded.first.image.pixels().any(|p| p[3] < 255);
    let levels = build_levels(rotate(decoded.first.image, turns));
    let base_level = levels
        .iter()
        .position(|l| l.width() as usize <= max && l.height() as usize <= max)
        .unwrap_or(levels.len() - 1);
    let textures = levels
        .iter()
        .enumerate()
        .skip(base_level)
        .map(|(i, l)| {
            let size = [l.width() as usize, l.height() as usize];
            let color = ColorImage::from_rgba_unmultiplied(size, l.as_raw());
            ctx.load_texture(format!("{name}#{i}"), color, req.options.texture_options)
        })
        .collect();
    // 拡大縮小エンジンのために、元の画素も残す。
    let source = levels.into_iter().next().map(Arc::new);
    // 2枚目以降は、別スレッドで再生しながら読む（最初のフレームと同じ段を作る）。
    let stream = decoded.animation.map(|source| {
        AnimStream::start(source, ctx.clone(), move |img| {
            build_levels(rotate(img, turns))
                .into_iter()
                .skip(base_level)
                .map(|l| {
                    let size = [l.width() as usize, l.height() as usize];
                    ColorImage::from_rgba_unmultiplied(size, l.as_raw())
                })
                .collect()
        })
    });
    Ok(LoadedImage {
        path: req.path.clone(),
        width,
        height,
        quarter_turns: turns,
        format: decoded.format,
        truncated: decoded.truncated,
        frames: vec![FrameTextures {
            textures,
            delay: decoded.first.delay,
        }],
        source,
        stream,
        shown_frame: 0,
        texture_options: req.options.texture_options,
        base_level,
        file_size,
        modified,
        bits_per_pixel: decoded.bits_per_pixel,
        has_alpha,
        load_time: start.elapsed(),
    })
}

/// 時計回りに `turns` 回、90° 回す。
fn rotate(img: RgbaImage, turns: u8) -> RgbaImage {
    use image::imageops;
    match turns % 4 {
        1 => imageops::rotate90(&img),
        2 => imageops::rotate180(&img),
        3 => imageops::rotate270(&img),
        _ => img,
    }
}

/// 段の最小の大きさ。これより小さい段は作らない。
const MIN_LEVEL_SIDE: u32 = 64;

/// 原寸から 1/2 ずつ縮めた段を作る（GPUのミップマップの代わり。大きく縮小しても荒れにくくする）。
/// 本格的な拡大縮小エンジン（Lanczos3 など）は別に入れる。
pub fn build_levels(base: RgbaImage) -> Vec<RgbaImage> {
    let mut levels = vec![base];
    loop {
        let last = levels.last().expect("non-empty");
        if last.width().max(last.height()) <= MIN_LEVEL_SIDE
            || last.width() == 1
            || last.height() == 1
        {
            break;
        }
        let next = halve(last);
        levels.push(next);
    }
    levels
}

/// 2×2の平均で半分にする。アルファで重みを付けて、透明部分の色がにじまないようにする。
/// （アニメーションでは毎フレーム呼ぶので、行ごとに切り出して速く回す。4つとも不透明なら単純な平均。）
pub fn halve(src: &RgbaImage) -> RgbaImage {
    let (w, h) = src.dimensions();
    let nw = w.div_ceil(2);
    let nh = h.div_ceil(2);
    let stride = w as usize * 4;
    let raw = src.as_raw();
    let mut out = vec![0u8; nw as usize * nh as usize * 4];
    for (y, out_row) in out.chunks_exact_mut(nw as usize * 4).enumerate() {
        let y0 = (2 * y).min(h as usize - 1);
        let y1 = (2 * y + 1).min(h as usize - 1);
        let r0 = &raw[y0 * stride..][..stride];
        let r1 = &raw[y1 * stride..][..stride];
        for (x, o) in out_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x0 = (2 * x).min(w as usize - 1) * 4;
            let x1 = (2 * x + 1).min(w as usize - 1) * 4;
            let px = [
                &r0[x0..x0 + 4],
                &r0[x1..x1 + 4],
                &r1[x0..x0 + 4],
                &r1[x1..x1 + 4],
            ];
            if px.iter().all(|p| p[3] == 255) {
                for c in 0..3 {
                    let s: u32 = px.iter().map(|p| p[c] as u32).sum();
                    o[c] = ((s + 2) / 4) as u8;
                }
                o[3] = 255;
                continue;
            }
            let a_sum: u32 = px.iter().map(|p| p[3] as u32).sum();
            for c in 0..3 {
                let s: u32 = px.iter().map(|p| p[c] as u32 * p[3] as u32).sum();
                // 全部が透明なら色は 0 のまま。
                o[c] = (s + a_sum / 2).checked_div(a_sum).unwrap_or(0) as u8;
            }
            o[3] = ((a_sum + 2) / 4) as u8;
        }
    }
    RgbaImage::from_raw(nw, nh, out).expect("size matches")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn halve_sizes_and_values() {
        let mut img = RgbaImage::new(3, 2);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = Rgba([(x * 100) as u8, (y * 100) as u8, 0, 255]);
        }
        let h = halve(&img);
        assert_eq!(h.dimensions(), (2, 1));
        assert_eq!(h.get_pixel(0, 0).0, [50, 50, 0, 255]);
        // 奇数幅の端は同じ列を2回使う。
        assert_eq!(h.get_pixel(1, 0).0, [200, 50, 0, 255]);
    }

    #[test]
    fn halve_ignores_color_of_transparent_pixels() {
        let mut img = RgbaImage::new(2, 2);
        img.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        img.put_pixel(1, 0, Rgba([0, 255, 0, 0]));
        img.put_pixel(0, 1, Rgba([0, 255, 0, 0]));
        img.put_pixel(1, 1, Rgba([0, 255, 0, 0]));
        let p = halve(&img).get_pixel(0, 0).0;
        assert_eq!(&p[..3], &[255, 0, 0]);
        assert_eq!(p[3], 64);
    }

    #[test]
    fn levels_stop_at_min_side() {
        let levels = build_levels(RgbaImage::new(1000, 300));
        let sizes: Vec<_> = levels.iter().map(|l| l.dimensions()).collect();
        assert_eq!(
            sizes,
            [(1000, 300), (500, 150), (250, 75), (125, 38), (63, 19)]
        );
        assert_eq!(build_levels(RgbaImage::new(10, 10)).len(), 1);
    }
}
