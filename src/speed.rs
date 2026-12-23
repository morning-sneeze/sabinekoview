//! 計測用（main には入れない）。
use std::time::Instant;
use std::{hint::black_box, sync::Arc};
use image::{ImageEncoder, RgbaImage};
use crate::{decode, resample};

fn photo(w: u32, h: u32) -> RgbaImage {
    let mut s = 1u32;
    RgbaImage::from_fn(w, h, |x, y| {
        s ^= s << 13; s ^= s >> 17; s ^= s << 5;
        let n = (s & 15) as f32;
        let (fx, fy) = (x as f32, y as f32);
        let a = ((fx * 0.011).sin() * (fy * 0.017).cos() * 60.0 + (fx * fy * 1e-5).sin() * 50.0 + 120.0 + n) as u8;
        image::Rgba([a, a.wrapping_add((x / 64) as u8 & 31), 255 - a, 255])
    })
}
fn bench(name: &str, mut f: impl FnMut()) {
    f();
    let mut t: Vec<f64> = (0..7).map(|_| { let s = Instant::now(); f(); s.elapsed().as_secs_f64() * 1e3 }).collect();
    t.sort_by(f64::total_cmp);
    println!("SPEED {name} {:.2} {:.2}", t[0], t[3]);
}
#[test]
#[ignore]
fn speed() {
    let big = photo(6000, 4000);
    let small = photo(2400, 1600);
    let rgb = image::DynamicImage::ImageRgba8(big.clone()).to_rgb8();
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 90).encode_image(&rgb).unwrap();
    let rgb = image::DynamicImage::ImageRgba8(small.clone()).to_rgb8();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png).write_image(rgb.as_raw(), 2400, 1600, image::ExtendedColorType::Rgb8).unwrap();
    let mut webp = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut webp).write_image(rgb.as_raw(), 2400, 1600, image::ExtendedColorType::Rgb8).unwrap();
    let mut svg = String::from("<svg xmlns='http://www.w3.org/2000/svg' width='1600' height='1200'>");
    for i in 0..5000 {
        svg += &format!("<path d='M{} {}q30 9 40 40t-50 8z' fill='#{:06x}' opacity='.7'/>", i * 7 % 1600, i * 13 % 1200, i * 3301 % 0xffffff);
    }
    svg += "</svg>";
    let mut list = vec![("jpeg24MP", jpg), ("png4MP", png), ("webp4MP", webp), ("svg5000", svg.into_bytes())];
    if let Some(p) = std::env::var_os("SPEED_JXL") { list.push(("jxl", std::fs::read(p).unwrap())); }
    for (name, bytes) in list {
        let b = Arc::new(bytes);
        bench(name, || { black_box(decode::decode_bytes(b.clone(), false).unwrap()); });
    }
    for (name, m) in [("lanczos", resample::Method::Lanczos3), ("integra", resample::Method::Integra)] {
        let p = resample::Params { dst_width: 3240, dst_height: 2160, region: resample::Region::full(3240, 2160), method: m, linear_light: false };
        bench(name, || { black_box(resample::resize(&big, &p)); });
    }
    bench("levels", || { black_box(crate::loader::halve(&big, true)); });
}
