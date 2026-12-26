//! アニメーションの全体のフレーム数を、画素を展開せずに数える。
//!
//! 開いた時点で全体の数を表示するため、ファイルの構造だけをたどる。途中で切れたファイルでは、
//! 最後までそろっているフレームだけを数える。1周読み終えたら、実際に読めた数に直す（`anim_stream`）。

/// GIF のフレーム数。フレームが無ければ None。
pub fn gif(b: &[u8]) -> Option<usize> {
    if !b.starts_with(b"GIF8") {
        return None;
    }
    let mut pos = 13 + color_table(*b.get(10)?);
    let mut count = 0;
    while let Some(&kind) = b.get(pos) {
        let data = match kind {
            // 拡張：種類の 1 バイトのあとに、中身が続く。知らない種類では、デコーダーも読むのをやめる。
            0x21 if matches!(b.get(pos + 1), Some(0x01 | 0xF9 | 0xFE | 0xFF)) => pos + 2,
            // フレーム：置き場所など、フレームの色の表、LZW の最小の符号長のあとに、中身が続く。
            0x2C => match b.get(pos + 9) {
                Some(&flags) => pos + 11 + color_table(flags),
                None => break,
            },
            _ => break,
        };
        let Some(end) = skip_sub_blocks(b, data) else {
            break;
        };
        count += usize::from(kind == 0x2C);
        pos = end;
    }
    (count > 0).then_some(count)
}

/// 色の表の大きさ（バイト）。
fn color_table(flags: u8) -> usize {
    match flags & 0x80 {
        0 => 0,
        _ => 3 << ((flags & 7) + 1),
    }
}

/// 長さ付きの区切りを、終わりの印（長さ 0）まで飛ばす。途中で切れていれば None。
fn skip_sub_blocks(b: &[u8], mut pos: usize) -> Option<usize> {
    loop {
        let len = usize::from(*b.get(pos)?);
        pos += 1 + len;
        if len == 0 {
            return Some(pos);
        }
    }
}

/// APNG のフレーム数。アニメーションに含まれない静止画（代わりに表示する絵）は数えない。
pub fn apng(b: &[u8]) -> Option<usize> {
    let mut rest = b.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let mut declared = None;
    let mut count = 0;
    // 中身がまだ続いているかもしれないフレームがある。
    let mut open = false;
    while let Some((head, body)) = rest.split_first_chunk::<8>() {
        let [a, b, c, d, name @ ..] = *head;
        let len = u32::from_be_bytes([a, b, c, d]) as usize;
        // 中身のあとに、確認用の 4 バイトが付く。
        let Some(next) = len.checked_add(4).and_then(|n| body.get(n..)) else {
            break;
        };
        match &name {
            b"acTL" => {
                declared = body.first_chunk().map(|n| u32::from_be_bytes(*n) as usize);
            }
            b"fcTL" => {
                count += usize::from(open);
                open = true;
            }
            b"IEND" => {
                count += usize::from(open);
                break;
            }
            _ => {}
        }
        rest = next;
    }
    Some(count.min(declared?)).filter(|&n| n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};

    fn picture(i: usize) -> RgbaImage {
        // 中身がいくつもの区切りに分かれる大きさの、模様のある絵。
        RgbaImage::from_fn(64, 48, |x, y| {
            let v = (x * 7 + y * 13 + x * y + i as u32 * 31) as u8;
            Rgba([v, v.wrapping_mul(3), v ^ 0x55, 255])
        })
    }

    fn make_gif(n: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = GifEncoder::new(&mut out);
        enc.set_repeat(Repeat::Infinite).unwrap();
        for i in 0..n {
            let delay = Delay::from_numer_denom_ms(50, 1);
            enc.encode_frame(Frame::from_parts(picture(i), 0, 0, delay))
                .unwrap();
        }
        drop(enc);
        out
    }

    /// `separate` なら、最初の絵をアニメーションに含めない。
    fn make_apng(n: usize, separate: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, 64, 48);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_animated(n as u32, 0).unwrap();
        enc.set_sep_def_img(separate).unwrap();
        let mut w = enc.write_header().unwrap();
        for i in 0..n + usize::from(separate) {
            w.write_image_data(picture(i).as_raw()).unwrap();
        }
        w.finish().unwrap();
        out
    }

    /// 実際に読めるフレームの数。
    fn decoded(bytes: &[u8], kind: crate::anim_stream::AnimKind) -> usize {
        crate::anim_stream::AnimSource::new(bytes.to_vec().into(), kind)
            .frames()
            .unwrap()
            .take_while(Result::is_ok)
            .count()
    }

    #[test]
    fn gif_frames_are_counted() {
        use crate::anim_stream::AnimKind::Gif;
        for n in [1, 2, 7] {
            let bytes = make_gif(n);
            assert_eq!(gif(&bytes), Some(n));
            assert_eq!(decoded(&bytes, Gif), n);
        }
        assert_eq!(gif(b"GIF89a"), None);
        assert_eq!(gif(b"not a gif"), None);
    }

    #[test]
    fn apng_frames_are_counted() {
        use crate::anim_stream::AnimKind::Apng;
        for (n, separate) in [(1, false), (2, false), (7, false), (3, true)] {
            let bytes = make_apng(n, separate);
            assert_eq!(apng(&bytes), Some(n), "{n} {separate}");
            assert_eq!(decoded(&bytes, Apng), n, "{n} {separate}");
        }
        let mut still = Vec::new();
        picture(0)
            .write_to(
                &mut std::io::Cursor::new(&mut still),
                image::ImageFormat::Png,
            )
            .unwrap();
        assert_eq!(apng(&still), None);
    }

    /// どこで切れていても、止まらずに、そろっているフレームだけを数える。
    #[test]
    fn cut_files_count_only_whole_frames() {
        for (bytes, count) in [
            (make_gif(3), gif as fn(&[u8]) -> Option<usize>),
            (make_apng(3, false), apng),
        ] {
            let mut last = 0;
            for end in 0..bytes.len() {
                let n = count(&bytes[..end]).unwrap_or(0);
                assert!(n >= last && n <= 3, "{end}: {last} {n}");
                last = n;
            }
            assert!(last >= 2);
            assert_eq!(count(&bytes), Some(3));
        }
    }
}
