//! パネルの置き場所（24 列 × 32px の段の升）。
//!
//! 決め（docs/DESIGN.md 10章「自由な並べ」）:
//! - パネルは自分の位置（列・段）と大きさを持つ。並びの順で位置が決まる詰め方はやめる（動かした物以外は動かない）。
//! - 上へ寄せる（重力）。空いた段は残さない。置いた所に他のパネルがあれば、そのパネルを下へ押す。
//! - 動かしている間は、動かす物を指の下に留め、ほかを寄せ直した形を見せる（落とす前に結果が分かる）。

use serde::{Deserialize, Serialize};

/// 升の列の数。
pub const COLS: u8 = 24;
/// 1 段の高さ（px。パネルの間の隙間を含む）。
pub const ROW_PX: f32 = 32.0;

/// 置き場所（左上の列・段と、幅〈列〉・高さ〈段〉）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rect {
    pub x: u8,
    pub y: u16,
    pub w: u8,
    pub h: u16,
}

impl Rect {
    pub fn bottom(&self) -> u16 {
        self.y + self.h
    }

    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.bottom() && o.y < self.bottom()
    }

    /// 升からはみ出さないように、また小さすぎないように直す。
    pub fn fit(self, min: (u8, u16)) -> Rect {
        let w = self.w.clamp(min.0.min(COLS), COLS);
        Rect { x: self.x.min(COLS - w), y: self.y, w, h: self.h.max(min.1) }
    }
}

/// いちばん下の段（升の高さ）。
pub fn depth(rects: &[Rect]) -> u16 {
    rects.iter().map(Rect::bottom).max().unwrap_or(0)
}

/// 上から順に、置けるいちばん上の所を探す（左を先に）。
pub fn first_fit(rects: &[Rect], w: u8, h: u16) -> Rect {
    let w = w.clamp(1, COLS);
    for y in 0..=depth(rects) {
        for x in 0..=COLS - w {
            let r = Rect { x, y, w, h };
            if !rects.iter().any(|o| o.overlaps(&r)) {
                return r;
            }
        }
    }
    Rect { x: 0, y: depth(rects), w, h }
}

/// 上へ寄せる。上にある物から順に、重ならない範囲でいちばん上へ。
/// pinned の物は動かさない（動かしている最中・落とした所）。ほかの物は、それに重なれば下へ押される。
pub fn compact(rects: &mut [Rect], pinned: Option<usize>) {
    let mut order: Vec<usize> = (0..rects.len()).filter(|&i| Some(i) != pinned).collect();
    order.sort_by_key(|&i| (rects[i].y, rects[i].x));
    let mut placed: Vec<Rect> = pinned.map(|i| rects[i]).into_iter().collect();
    for i in order {
        let mut r = rects[i];
        r.y = 0;
        while placed.iter().any(|o| o.overlaps(&r)) {
            // 重なった物のすぐ下まで飛ぶ（1 段ずつ探さない）
            r.y = placed.iter().filter(|o| o.overlaps(&r)).map(Rect::bottom).max().unwrap_or(r.y + 1);
        }
        rects[i] = r;
        placed.push(r);
    }
}

/// i 番目を target へ動かした（大きさを変えた）ときの並び。落とした後の形（target を留めて寄せ、最後に全部を上へ寄せる）。
pub fn arrange(rects: &[Rect], i: usize, target: Rect) -> Vec<Rect> {
    let mut v = rects.to_vec();
    v[i] = target;
    compact(&mut v, Some(i));
    compact(&mut v, None);
    v
}

/// 古い形（12 列・1 段 146px の升）の位置を、今の升に移す。
pub fn from_legacy(x: u8, y: u16, w: u8, h: u8) -> Rect {
    const OLD_STEP: u32 = 146;
    let row = |v: u32| ((v * OLD_STEP + ROW_PX as u32 / 2) / ROW_PX as u32) as u16;
    let (top, bot) = (row(y as u32), row(y as u32 + h as u32));
    Rect { x: x * 2, y: top, w: w * 2, h: bot - top }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: u8, y: u16, w: u8, h: u16) -> Rect {
        Rect { x, y, w, h }
    }

    fn no_overlap(v: &[Rect]) {
        for (i, a) in v.iter().enumerate() {
            for b in &v[i + 1..] {
                assert!(!a.overlaps(b), "{a:?} と {b:?} が重なる");
            }
        }
    }

    #[test]
    fn compaction_lifts_everything_up_without_overlap() {
        let mut v = vec![r(0, 5, 12, 4), r(12, 9, 12, 4), r(0, 20, 24, 6)];
        compact(&mut v, None);
        assert_eq!(v, vec![r(0, 0, 12, 4), r(12, 0, 12, 4), r(0, 4, 24, 6)]);
    }

    /// 動かした物以外は、押されない限り動かない（並びの順で全部が組み替わらない）。
    #[test]
    fn moving_one_panel_leaves_the_others_where_they_were() {
        let v = vec![r(0, 0, 6, 5), r(6, 0, 6, 5), r(12, 0, 6, 5), r(18, 0, 6, 5), r(0, 5, 16, 9), r(16, 5, 8, 9)];
        // 右下の横棒を左上の数字と同じ列へ（数字を押し下げる）
        let out = arrange(&v, 5, r(0, 0, 8, 9));
        no_overlap(&out);
        assert_eq!(out[5], r(0, 0, 8, 9), "落とした所に置く");
        assert_eq!(out[2], v[2], "当たらない物は動かない");
        assert_eq!(out[3], v[3]);
        assert!(out[0].y >= 9 && out[1].y >= 9, "当たった物は下へ: {out:?}");
    }

    /// 下の物と入れ替えるには、その物より下まで引く（少し下げただけでは並びは変わらない）。
    #[test]
    fn dragging_below_swaps_and_a_small_nudge_snaps_back() {
        let v = vec![r(0, 0, 24, 4), r(0, 4, 24, 4)];
        assert_eq!(arrange(&v, 0, r(0, 6, 24, 4)), vec![r(0, 4, 24, 4), r(0, 0, 24, 4)]);
        assert_eq!(arrange(&v, 0, r(0, 2, 24, 4)), v);
    }

    #[test]
    fn resizing_pushes_the_neighbour_below_down() {
        let v = vec![r(0, 0, 12, 5), r(0, 5, 12, 5), r(12, 0, 12, 10)];
        let out = arrange(&v, 0, r(0, 0, 12, 8));
        assert_eq!(out[1], r(0, 8, 12, 5));
        assert_eq!(out[2], v[2]);
    }

    #[test]
    fn new_panels_go_into_the_first_hole() {
        let v = vec![r(0, 0, 18, 5), r(0, 5, 24, 9)];
        assert_eq!(first_fit(&v, 6, 5), r(18, 0, 6, 5));
        assert_eq!(first_fit(&v, 8, 5), r(0, 14, 8, 5), "入らなければ一番下");
    }

    #[test]
    fn fit_keeps_a_panel_inside_the_grid() {
        assert_eq!(r(20, 3, 10, 1).fit((4, 4)), r(14, 3, 10, 4));
        assert_eq!(r(22, 0, 2, 2).fit((6, 5)), r(18, 0, 6, 5));
        assert_eq!(r(0, 0, 40, 5).fit((4, 4)), r(0, 0, 24, 5));
    }

    /// 古い升（12 列・146px）から移しても、重ならず、見た目の高さがほぼ同じ。
    #[test]
    fn legacy_cells_convert_without_overlap() {
        let a = from_legacy(0, 0, 3, 1);
        let b = from_legacy(0, 1, 8, 2);
        let c = from_legacy(0, 3, 12, 3);
        assert_eq!((a.x, a.w), (0, 6));
        assert_eq!(a.bottom(), b.y);
        assert_eq!(b.bottom(), c.y);
        assert!((a.h as f32 * ROW_PX - 146.0).abs() <= ROW_PX / 2.0, "{a:?}");
    }
}
