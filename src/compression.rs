//! 画像が可逆で圧縮されているかを、画素を読まずに調べる（シート No.202）。

use std::io::Read;
use std::path::Path;

use crate::jxl;
use crate::source::{self, Input};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    Lossless,
    Lossy,
    /// アニメーション WebP は、フレームごとに選べる。それぞれのフレームの数。
    Mixed {
        lossless: usize,
        lossy: usize,
    },
}

/// ファイルから調べる。GIF・PNG・WebP・JPEG XL のほかは None。
pub fn read(path: &Path) -> Option<Compression> {
    let mut file = source::open(path).ok()?;
    let mut head = [0; 12];
    file.read_exact(&mut head).ok()?;
    if head.starts_with(b"GIF8") || head.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(Compression::Lossless);
    }
    if head.starts_with(b"RIFF") && head.ends_with(b"WEBP") {
        return webp(&mut *file);
    }
    if jxl::is_jxl(&head) {
        return Some(match jxl::is_lossless(&source::read(path).ok()?)? {
            true => Compression::Lossless,
            false => Compression::Lossy,
        });
    }
    None
}

/// 先頭の 12 バイトの後から、チャンクの名前だけをたどって数える。
fn webp(file: &mut dyn Input) -> Option<Compression> {
    let (mut lossless, mut lossy) = (0, 0);
    let mut head = [0; 8];
    while file.read_exact(&mut head).is_ok() {
        let [a, b, c, d, size @ ..] = head;
        let size = i64::from(u32::from_le_bytes(size));
        let skip = match &[a, b, c, d] {
            // フレームの置き場所などの 16 バイトだけを飛ばし、中のチャンクもたどる。
            b"ANMF" => 16,
            b"VP8L" => {
                lossless += 1;
                size + (size & 1)
            }
            b"VP8 " => {
                lossy += 1;
                size + (size & 1)
            }
            _ => size + (size & 1),
        };
        file.seek_relative(skip).ok()?;
    }
    match (lossless, lossy) {
        (0, 0) => None,
        (_, 0) => Some(Compression::Lossless),
        (0, _) => Some(Compression::Lossy),
        _ => Some(Compression::Mixed { lossless, lossy }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = name.to_vec();
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out.resize(out.len().next_multiple_of(2), 0);
        out
    }

    fn frame(chunks: &[Vec<u8>]) -> Vec<u8> {
        chunk(b"ANMF", &[vec![0; 16], chunks.concat()].concat())
    }

    #[test]
    fn webp_frames_are_counted() {
        let check = |chunks: &[Vec<u8>]| webp(&mut Cursor::new(chunks.concat()));
        // 奇数の長さの中身には、1 バイトの詰め物が付く。
        let lossless = || chunk(b"VP8L", &[1; 5]);
        let lossy = || chunk(b"VP8 ", &[2; 7]);
        let alpha = || chunk(b"ALPH", &[3; 3]);
        let head = || chunk(b"VP8X", &[0; 10]);
        assert_eq!(check(&[lossless()]), Some(Compression::Lossless));
        // 透明度だけが可逆でも、色は非可逆。
        assert_eq!(check(&[head(), alpha(), lossy()]), Some(Compression::Lossy));
        let animated = [head(), chunk(b"ANIM", &[0; 6]), frame(&[lossless()])].concat();
        assert_eq!(
            check(&[animated.clone(), frame(&[lossless()])]),
            Some(Compression::Lossless)
        );
        assert_eq!(
            check(&[animated, frame(&[alpha(), lossy()]), frame(&[lossy()])]),
            Some(Compression::Mixed {
                lossless: 1,
                lossy: 2
            })
        );
        assert_eq!(check(&[head()]), None);
    }
}
