//! アプリのアイコン（exe・窓・タスクバー・起動画面）を描く。作るとき build.rs が読む（外のプログラムを起こさない）。
//!
//! 絵: 藍から青緑へ移る角の丸い地に、ボードの 3 枚のパネル（上に横長の 1 枚、下に 2 枚）。
//! 左下のパネルに伸びていく棒、右下のパネルに琥珀の点（「ひと目で目に入る 1 つの数」）。
//! アプリの仕事「データをパネルに並べ、要る数がひと目で分かる」をそのまま絵にした。
//! 形は「中心からの距離」（SDF）で書き、縁は 1px の幅でぼかす（どの大きさでも同じ式で描け、縮めて潰れない）。
//! 描いた物は .ico・.png にして書き出す（リポジトリには置かない。同じ絵を 2 か所に持たない）。

use flate2::{write::ZlibEncoder, Compression, Crc};
use std::io::Write;

/// .ico に入れる大きさ（Windows が表示の倍率で選ぶ）
pub const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

type Rgb = [f64; 3];

const fn hex(h: u32) -> Rgb {
    [((h >> 16) & 255) as f64 / 255.0, ((h >> 8) & 255) as f64 / 255.0, (h & 255) as f64 / 255.0]
}

/// 画面の主の色（theme::pal::ACC）と同じ藍、画面の「良い」の青緑、注意を引く琥珀。
pub const INDIGO: u32 = 0x4338ca;
pub const TEAL: u32 = 0x0d9488;
pub const AMBER: u32 = 0xf59e0b;
const PALE: Rgb = hex(0xf5f7ff);
const BAR: Rgb = hex(0x4f46e5);

/// 琥珀の点の中心と半径（座標は 0〜1）
pub const DOT: (f64, f64, f64) = (0.665, 0.615, 0.085);

/// 形（中心からの距離）
enum Shape {
    RoundRect { cx: f64, cy: f64, hw: f64, hh: f64, r: f64 },
    Circle { cx: f64, cy: f64, r: f64 },
}

impl Shape {
    fn rect(x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> Self {
        Shape::RoundRect { cx: (x0 + x1) / 2.0, cy: (y0 + y1) / 2.0, hw: (x1 - x0) / 2.0, hh: (y1 - y0) / 2.0, r }
    }

    fn dist(&self, x: f64, y: f64) -> f64 {
        match *self {
            Shape::RoundRect { cx, cy, hw, hh, r } => {
                let (qx, qy) = ((x - cx).abs() - hw + r, (y - cy).abs() - hh + r);
                qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
            }
            Shape::Circle { cx, cy, r } => (x - cx).hypot(y - cy) - r,
        }
    }
}

/// 塗り（地は左上の藍から右下の青緑へ）
enum Paint {
    Ground,
    Flat(Rgb),
}

impl Paint {
    fn at(&self, x: f64, y: f64) -> Rgb {
        match self {
            Paint::Ground => {
                let (a, b) = (hex(INDIGO), hex(TEAL));
                let t = ((x + y) / 2.0).clamp(0.0, 1.0);
                [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
            }
            Paint::Flat(c) => *c,
        }
    }
}

/// 描く順（後ろほど上）
fn shapes() -> Vec<(Shape, Paint)> {
    let mut s = vec![
        (Shape::rect(0.06, 0.06, 0.94, 0.94, 0.2), Paint::Ground),
        // 上の横長のパネルと、その中の数の線（見出しの数）
        (Shape::rect(0.19, 0.19, 0.81, 0.37, 0.05), Paint::Flat(PALE)),
        (Shape::rect(0.26, 0.255, 0.52, 0.305, 0.025), Paint::Flat(BAR)),
        // 下の 2 枚
        (Shape::rect(0.19, 0.43, 0.48, 0.81, 0.05), Paint::Flat(PALE)),
        (Shape::rect(0.52, 0.43, 0.81, 0.81, 0.05), Paint::Flat(PALE)),
    ];
    // 伸びていく 3 本の棒
    for (i, h) in [0.12, 0.2, 0.28].into_iter().enumerate() {
        let x = 0.25 + i as f64 * 0.067;
        s.push((Shape::rect(x, 0.74 - h, x + 0.045, 0.74, 0.012), Paint::Flat(BAR)));
    }
    s.push((Shape::Circle { cx: DOT.0, cy: DOT.1, r: DOT.2 }, Paint::Flat(hex(AMBER))));
    s
}

/// size×size の RGBA（行ごとに並べた 1 つの列）。
pub fn rgba(size: u32) -> Vec<u8> {
    let px = 1.0 / size as f64;
    let shapes = shapes();
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for j in 0..size {
        let y = (j as f64 + 0.5) / size as f64;
        for i in 0..size {
            let x = (i as f64 + 0.5) / size as f64;
            let (mut c, mut a) = ([0.0f64; 3], 0.0f64);
            for (shape, paint) in &shapes {
                let cov = (0.5 - shape.dist(x, y) / px).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let p = paint.at(x, y);
                c = [0, 1, 2].map(|k| p[k] * cov + c[k] * (1.0 - cov));
                a = cov + a * (1.0 - cov);
            }
            let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8;
            if a > 0.0 {
                out.extend([byte(c[0] / a), byte(c[1] / a), byte(c[2] / a), (a * 255.0).round_ties_even() as u8]);
            } else {
                out.extend([0, 0, 0, 0]);
            }
        }
    }
    out
}

/// PNG（RGBA・8 ビット）。
pub fn png(size: u32) -> Vec<u8> {
    let rows = rgba(size);
    let mut raw = Vec::with_capacity(rows.len() + size as usize);
    for row in rows.chunks((size * 4) as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
    z.write_all(&raw).expect("圧縮");
    let mut ihdr = vec![];
    ihdr.extend(size.to_be_bytes());
    ihdr.extend(size.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(&b"IHDR"[..], ihdr), (b"IDAT", z.finish().expect("圧縮")), (b"IEND", vec![])] {
        out.extend((data.len() as u32).to_be_bytes());
        let mut crc = Crc::new();
        crc.update(kind);
        crc.update(&data);
        out.extend(kind);
        out.extend(data);
        out.extend(crc.sum().to_be_bytes());
    }
    out
}

/// .ico（中身は大きさごとの PNG。Windows Vista 以降が読む形）。
pub fn ico() -> Vec<u8> {
    let images: Vec<Vec<u8>> = SIZES.iter().map(|&s| png(s)).collect();
    let mut out = vec![];
    for v in [0u16, 1, images.len() as u16] {
        out.extend(v.to_le_bytes());
    }
    let mut offset = 6 + 16 * images.len() as u32;
    for (s, data) in SIZES.iter().zip(&images) {
        out.extend([(s % 256) as u8, (s % 256) as u8, 0, 0]);
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for data in images {
        out.extend(data);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(px: &[u8], size: u32, x: f64, y: f64) -> [u8; 4] {
        let (i, j) = ((x * size as f64) as usize, (y * size as f64) as usize);
        let o = (j * size as usize + i) * 4;
        px[o..o + 4].try_into().unwrap()
    }

    /// 琥珀の点・淡いパネル・角の外は透明・地は藍から青緑。どの大きさでも .ico に入る
    #[test]
    fn draws_the_picture() {
        let px = rgba(256);
        let [r, g, b, a] = at(&px, 256, DOT.0, DOT.1);
        assert!(r > 230 && g > 140 && b < 40 && a == 255, "琥珀の点 {:?}", (r, g, b, a));
        let [r, g, b, _] = at(&px, 256, 0.7, 0.3);
        assert!(r > 230 && g > 230 && b > 240, "上のパネル");
        assert_eq!(at(&px, 256, 0.01, 0.01)[3], 0, "角の外は透明");
        let [r, _, b, a] = at(&px, 256, 0.07, 0.3);
        assert!(b > r && a == 255, "左上は藍");
        let [r, g, _, _] = at(&px, 256, 0.88, 0.88);
        assert!(g > r, "右下は青緑");
        let ico = ico();
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]) as usize, SIZES.len());
        assert_eq!(&png(16)[1..4], b"PNG");
    }
}
