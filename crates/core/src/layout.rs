//! パネルの置き場所（24 列 × 32px の段の升）。
//!
//! 決め（docs/DESIGN.md 10章「自由な並べ」）:
//! - パネルは自分の位置（列・段）と大きさを持つ。並びの順で位置が決まる詰め方はやめる（動かした物以外は動かない）。
//! - 上へ寄せる（重力）。空いた段は残さない。置いた所に他のパネルがあれば、そのパネルを下へ押す。
//! - 動かしている間は、動かす物を指の下に留め、ほかを寄せ直した形を見せる（落とす前に結果が分かる）。
//! - 広げた（大きさを変えた）とき、横に並んでいた物は、同じ段の空いた幅に収まるなら縮めて横に残す（最小の幅まで）。
//!   下へ押すと、押された物の横に穴が残り、並びも崩れる（v0.6.1 R5）。収まらなければ今までどおり下へ押す。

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

    /// o を丸ごと含む。
    pub fn covers(&self, o: &Rect) -> bool {
        self.x <= o.x && o.x + o.w <= self.x + self.w && self.y <= o.y && o.bottom() <= self.bottom()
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

/// 1 画面に収めるときの、段の高さの下限と上限（px）。下限より細かくなるなら収めず、下へ積む（字が読めない高さにしない）。
/// 上限は、パネルが少ないページで図を伸ばしすぎない値（3 倍まで。縦 1000px の棒のような形にしない。v0.11.0）。
/// 中身の決まったパネル（横棒・数字など）は、さらに suggest::stretch_cap で中身の高さまでに抑える
pub const FIT_MIN: f32 = 26.0;
pub const FIT_MAX: f32 = ROW_PX * 3.0;

/// 1 画面に収める段の高さ（px）。高さ height の所へ depth 段を入れる。下限より細かくなるなら None（下へ積む）。
pub fn fit_row(height: f32, depth: u16) -> Option<f32> {
    if depth == 0 {
        return Some(ROW_PX);
    }
    let row = height / depth as f32;
    (row >= FIT_MIN).then(|| row.min(FIT_MAX))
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
/// mins はパネルごとの最小の幅・高さ（rects と同じ順）。大きさだけを変えたとき（左上が同じ）、横に並んでいた物を
/// 同じ段の空いた幅へ縮めて残すのに使う。
pub fn arrange(rects: &[Rect], mins: &[(u8, u16)], i: usize, target: Rect) -> Vec<Rect> {
    arrange_with(rects, mins, i, target, true)
}

/// arrange の本体。bands: 帯の中の並べ替え・段の差し込み（into_band）をするか（人が引いて動かしたとき。
/// 写しを下に置くときは、すぐ下にそのままの幅で置きたいのでしない）。
pub fn arrange_with(rects: &[Rect], mins: &[(u8, u16)], i: usize, target: Rect, bands: bool) -> Vec<Rect> {
    let mut v = rects.to_vec();
    let before = v[i];
    v[i] = target;
    if (before.x, before.y) == (target.x, target.y) {
        make_room_beside(&mut v, mins, i, before);
    } else if !swap_into(&mut v, i, before) && bands {
        into_band(&mut v, mins, i, before);
    }
    compact(&mut v, Some(i));
    compact(&mut v, None);
    // 押された物は、そのまま入る上の空きへ移す。それでも同じ段に残る隙間は、押された物を横へ伸ばして埋める
    // （押されていない物の大きさは変えない。縦には伸ばさない: 中が空いたパネルになる。影に同じ形を見せるので、結果は読める）
    lift_into_holes(&mut v, Some(i));
    // 伸ばしてよいのは、押された物と、動かした物・縮めた物が抜けた段に並んでいた物（抜けた所に穴を残さない。
    // 縮めたときも同じ: 狭めた分は横の物が使う。v0.10.0 の 8 回目の評価）
    let vacated = !target.covers(&before);
    let may: Vec<bool> =
        (0..v.len()).map(|j| j != i && (v[j] != rects[j] || (vacated && v[j].y < before.bottom() && before.y < v[j].bottom()))).collect();
    stretch_into_holes(&mut v, |j| may[j], false);
    // 置いた物の横に、端まで続く細い空きが残るなら、置いた物を端まで伸ばす（端に使えない隙間を残さない）
    stretch_to_edge(&mut v, i);
    // 最後に全部を上へ寄せる（落とした後の整え〈Board::settle〉と同じ形にする。影＝結果）
    compact(&mut v, None);
    v
}

/// 動かした i が、同じ段（上の端がそろった帯）に並ぶ物だけに当たったときの並べ方（v0.11.0 の評価: 引くと全体が組み替わる）。
/// - 帯に入る幅があれば、帯の中で並べ替える（i を落とした所の順に入れ、左から詰める。高さは帯にそろえる）。
/// - 入らなければ、帯の上に i だけの段（端から端まで）を差し込み、帯から下を i の高さだけ下げる（帯の形は崩さない）。
///
/// Web のダッシュボードで札を並べ替えるときと同じく、動くのはその帯（と下の物）だけ。当てはまらなければ false。
fn into_band(v: &mut [Rect], mins: &[(u8, u16)], i: usize, before: Rect) -> bool {
    let t = v[i];
    let hit: Vec<usize> = (0..v.len()).filter(|&j| j != i && v[j].overlaps(&t)).collect();
    let Some(&first) = hit.first() else { return false };
    let y0 = v[first].y;
    if hit.iter().any(|&j| v[j].y != y0) {
        return false;
    }
    let mut band: Vec<usize> = (0..v.len()).filter(|&j| j != i && v[j].y == y0).collect();
    let width: u16 = band.iter().map(|&j| v[j].w as u16).sum::<u16>() + t.w as u16;
    if width <= COLS as u16 {
        // 落とした所（中心）より右に中心がある物の前に入れる
        let centre = |r: &Rect| r.x as u16 * 2 + r.w as u16;
        band.sort_by_key(|&j| v[j].x);
        let at = band.iter().position(|&j| centre(&v[j]) > centre(&t)).unwrap_or(band.len());
        // 同じ帯の中で、並びの順が変わらない少しの動き（横へ 1 升など）は、ここでは扱わない（ふだんの寄せ方に任せる）
        if before.y == y0 && at == band.iter().filter(|&&j| v[j].x < before.x).count() {
            return false;
        }
        band.insert(at, i);
        // 帯の物が同じ高さなら、入れた物もその高さに（並んだ札の上下の端をそろえる。最小の高さは守る）
        let h = v[first].h;
        if band.iter().filter(|&&j| j != i).all(|&j| v[j].h == h) && h >= mins.get(i).map_or(1, |m| m.1) {
            v[i].h = h;
        }
        let mut x = 0;
        for &j in &band {
            v[j] = Rect { x, y: y0, ..v[j] };
            x += v[j].w;
        }
    } else if t.y < y0 {
        // 帯より上の端で離した（少し下げただけ）なら、ここでは扱わない（元の所へ戻る）
        return false;
    } else {
        // 帯の上に段を差し込む: 帯から下の物（i 以外）を i の高さだけ下げる
        let dh = t.h;
        for (j, r) in v.iter_mut().enumerate() {
            if j != i && r.y >= y0 {
                r.y += dh;
            }
        }
        // 差し込んだ段は端から端まで（横に空きを残すと、下の帯の物がそこへ上がって帯が崩れる）
        v[i] = Rect { x: 0, y: y0, w: COLS, h: t.h };
    }
    true
}

/// 動かした i が 1 つの物にだけ重なり、その物が i の元の所（左上）にそのまま入るなら、入れ替える。
/// 数字のパネルどうしのように、同じ大きさの物を並べ替えるとき、押し下げて段を崩さない。
fn swap_into(v: &mut [Rect], i: usize, before: Rect) -> bool {
    let hit: Vec<usize> = (0..v.len()).filter(|&j| j != i && v[j].overlaps(&v[i])).collect();
    let [j] = hit[..] else { return false };
    let spot = Rect { x: before.x.min(COLS - v[j].w), y: before.y, ..v[j] };
    let free = !spot.overlaps(&v[i]) && !(0..v.len()).any(|k| k != i && k != j && v[k].overlaps(&spot));
    if free {
        v[j] = spot;
    }
    free
}

/// 空きを埋める（v0.10.0。置いた・外した・広げた後に、パネルの間に空きを残さない）。上げてから伸ばす。
/// pinned の物は動かさない・伸ばさない（落とした所・広げた物は人が決めた形）。
pub fn fill_holes(v: &mut [Rect], pinned: Option<usize>) {
    lift_into_holes(v, pinned);
    stretch_into_holes(v, |j| Some(j) != pinned, true);
}

/// 下にあるパネルを、それがそのまま収まる上の空きへ移す（上ほど・元の列に近いほど先）。大きさは変えない。
pub fn lift_into_holes(v: &mut [Rect], pinned: Option<usize>) {
    for _ in 0..v.len().max(1) * 2 {
        let mut changed = false;
        let mut order: Vec<usize> = (0..v.len()).filter(|&i| Some(i) != pinned).collect();
        order.sort_by_key(|&i| (v[i].y, v[i].x));
        for i in order {
            let r = v[i];
            let free = |c: &Rect, v: &[Rect]| !v.iter().enumerate().any(|(j, o)| j != i && o.overlaps(c));
            let best = (0..r.y)
                .flat_map(|y| (0..=COLS - r.w).map(move |x| Rect { x, y, ..r }))
                .filter(|c| free(c, v))
                .min_by_key(|c| (c.y, (c.x as i16 - r.x as i16).abs()));
            if let Some(c) = best {
                v[i] = c;
                changed = true;
            }
        }
        compact(v, pinned);
        if !changed {
            break;
        }
    }
}

/// 上げても残る空きは、となりのパネルを伸ばして埋める。伸ばすのは、その空きが「下に物があるのに何も無い」所
/// （穴）になっているときだけ。左右へは、そのパネルの段の間ずっと空いている列へ。下へは、その幅で全部空いている段へ。
/// may: 伸ばしてよい物（番号で）。
/// grow_down: 下へも伸ばすか（物が無くなったときだけ。動かしたときは横だけ）。
pub fn stretch_into_holes(v: &mut [Rect], may: impl Fn(usize) -> bool, grow_down: bool) {
    let free = |v: &[Rect], c: &Rect| !v.iter().any(|o| o.overlaps(c));
    // その列で、from 段より下に物があるか（＝そこが空いていれば穴）
    let below = |v: &[Rect], x: u8, from: u16| v.iter().any(|o| o.y >= from && o.x <= x && x < o.x + o.w);
    for i in (0..v.len()).filter(|&i| may(i)) {
        loop {
            let r = v[i];
            let right = Rect { x: r.x + r.w, w: 1, ..r };
            if r.x + r.w < COLS && free(v, &right) && below(v, right.x, r.bottom()) {
                v[i].w += 1;
                continue;
            }
            let left = Rect { x: r.x.wrapping_sub(1), w: 1, ..r };
            if r.x > 0 && free(v, &left) && below(v, left.x, r.bottom()) {
                v[i].x -= 1;
                v[i].w += 1;
                continue;
            }
            let down = Rect { y: r.bottom(), h: 1, ..r };
            if grow_down && free(v, &down) && (r.x..r.x + r.w).any(|x| below(v, x, down.bottom())) {
                v[i].h += 1;
                continue;
            }
            break;
        }
    }
}

/// i の横に、升の端まで空いている所が続き、その下に物がある（＝穴になる）なら、i をその端まで伸ばす。
fn stretch_to_edge(v: &mut [Rect], i: usize) {
    let r = v[i];
    let free_col = |v: &[Rect], x: u8| {
        let c = Rect { x, w: 1, ..r };
        let below = v.iter().any(|o| o.y >= r.bottom() && o.x <= x && x < o.x + o.w);
        !v.iter().enumerate().any(|(j, o)| j != i && o.overlaps(&c)) && below
    };
    let (right, left) = ((r.x + r.w..COLS).all(|x| free_col(v, x)), (0..r.x).all(|x| free_col(v, x)));
    if r.x + r.w < COLS && right {
        v[i].w = COLS - r.x;
    }
    if r.x > 0 && left {
        v[i].w += r.x;
        v[i].x = 0;
    }
}

/// 段の数を cap 以下にする（1 画面に収める型で、パネルが多くて段が細かくなりすぎるとき。v0.10.0）。
/// 高さに余り（最小より高い分）のある物を、同じ段に並ぶ物ごと 1 段ずつ低くし、そのたびに上へ寄せる。
/// 低くして段の数が減る組のうち、余りのいちばん大きい組から。どれを低くしても減らなければやめる（最小の大きさは守る）。
/// 収まったら true。
/// elastic: 低くしても中身が欠けない物（推移・散布図など、描き縮めるだけの物）。横棒・明細のように低くすると行が隠れる物より
/// 先に低くする（ただし 1 つだけを最小まで潰さないよう、余りの大きさと合わせて決める）。
pub fn squeeze(v: &mut [Rect], mins: &[(u8, u16)], elastic: &[bool], cap: u16) -> bool {
    let min_h = |j: usize| mins.get(j).map_or(1, |m| m.1).max(1);
    for _ in 0..(v.len() * 64).max(1) {
        let now = depth(v);
        if now <= cap {
            return true;
        }
        // 同じ段で始まり同じ高さの物は 1 組（並びの頭と底をそろえたまま低くする）
        let mut groups: Vec<Vec<usize>> = vec![];
        for j in 0..v.len() {
            match groups.iter_mut().find(|g| v[g[0]].y == v[j].y && v[g[0]].h == v[j].h) {
                Some(g) => g.push(j),
                None => groups.push(vec![j]),
            }
        }
        let best = groups
            .iter()
            .filter(|g| g.iter().all(|&j| v[j].h > min_h(j)))
            .filter_map(|g| {
                let mut w = v.to_vec();
                for &j in g {
                    w[j].h -= 1;
                }
                compact(&mut w, None);
                // 余りの大きい組から。描き縮めるだけの物は余りを 1.5 倍に見る（先に低くなるが、低くなり切る前にほかの番も来る）
                let slack = g.iter().map(|&j| v[j].h - min_h(j)).min().unwrap_or(0);
                let soft = g.iter().all(|&j| elastic.get(j).copied().unwrap_or(false));
                (depth(&w) < now).then_some((slack * if soft { 3 } else { 2 }, w))
            })
            .max_by_key(|(key, _)| *key);
        match best {
            Some((_, w)) => v.copy_from_slice(&w),
            None => return false,
        }
    }
    depth(v) <= cap
}

/// 大きさを変えた i 番目（前は before）に当たる、横に並んでいた物を、同じ段の空いた幅へ寄せる・縮める。
/// 並んでいた側（左か右）の空きだけを見る。最小の幅に足りなければ動かさない（後で下へ押される）。
fn make_room_beside(v: &mut [Rect], mins: &[(u8, u16)], i: usize, before: Rect) {
    let t = v[i];
    for j in 0..v.len() {
        let o = v[j];
        let beside = o.y < before.bottom() && before.y < o.bottom();
        if j == i || !beside || !o.overlaps(&t) {
            continue;
        }
        // 段の帯 [o.y, o.bottom) で、ほかの物が使っている列
        let used = |x: u8| v.iter().enumerate().any(|(k, r)| k != j && r.x <= x && x < r.x + r.w && r.y < o.bottom() && o.y < r.bottom());
        let right = o.x * 2 + o.w >= t.x * 2 + t.w;
        let (lo, hi) = if right {
            let lo = t.x + t.w;
            (lo, (lo..COLS).find(|&x| used(x)).unwrap_or(COLS))
        } else {
            let hi = t.x;
            ((0..hi).rev().find(|&x| used(x)).map_or(0, |x| x + 1), hi)
        };
        let room = hi.saturating_sub(lo);
        let min_w = mins.get(j).map_or(1, |m| m.0);
        if room >= min_w.max(1) {
            let w = o.w.min(room);
            v[j] = Rect { x: if right { lo } else { hi - w }, w, ..o };
        }
    }
}

/// 穴の数（升の段のうち、下にパネルがあるのに何も無い升の数）。並べ方の物差し（少ないほど詰まって見やすい）。
pub fn holes(rects: &[Rect]) -> usize {
    let mut n = 0;
    for x in 0..COLS {
        let covered = |y: u16| rects.iter().any(|r| r.x <= x && x < r.x + r.w && r.y <= y && y < r.bottom());
        let low = rects.iter().filter(|r| r.x <= x && x < r.x + r.w).map(Rect::bottom).max().unwrap_or(0);
        n += (0..low).filter(|&y| !covered(y)).count();
    }
    n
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
        let out = arrange(&v, &[(1, 1); 6], 5, r(0, 0, 8, 9));
        no_overlap(&out);
        assert_eq!(out[5], r(0, 0, 8, 9), "落とした所に置く");
        assert_eq!(out[2], v[2], "当たらない物は動かない");
        assert_eq!(out[3], v[3]);
        // 当たった物は、下へ押すのでなく、収まる上の空き（落とした物の横）へ移る（v0.10.0）
        assert!(out[0].y < 9 && out[1].y < 9, "{out:?}");
        assert_eq!((out[0].h, out[1].h), (5, 5), "高さは変えない（隙間は横へ伸ばして埋める）");
        let pushed_down = {
            let mut w = v.clone();
            w[5] = r(0, 0, 8, 9);
            compact(&mut w, Some(5));
            w
        };
        assert!(holes(&out) < holes(&pushed_down), "{} / {}", holes(&out), holes(&pushed_down));
        assert!(holes(&out) <= 48, "{out:?}");
    }

    /// 1 画面に収める: 余りのある物から低くして、段の数を cap 以下にする。最小の大きさは守り、並びの頭はそろったまま。
    #[test]
    fn squeeze_fits_the_board_into_the_screen() {
        // 数字 4 つ（最小 4 段）・推移と横棒（9 段）・全幅の推移（12 段）・明細（10 段）= 35 段
        let mut v = vec![
            r(0, 0, 6, 4),
            r(6, 0, 6, 4),
            r(12, 0, 6, 4),
            r(18, 0, 6, 4),
            r(0, 4, 16, 9),
            r(16, 4, 8, 9),
            r(0, 13, 24, 12),
            r(0, 25, 24, 10),
        ];
        let mins = vec![(4, 4), (4, 4), (4, 4), (4, 4), (6, 5), (4, 5), (6, 5), (6, 4)];
        // 推移（4・6 番）は低くしても欠けない。横棒（5 番）・明細（7 番）より先に低くする
        let elastic = vec![false, false, false, false, true, false, true, false];
        assert!(squeeze(&mut v, &mins, &elastic, 28));
        assert!(depth(&v) <= 28, "{v:?}");
        assert!(v.iter().zip(&mins).all(|(r, m)| r.h >= m.1), "{v:?}");
        assert_eq!(v[4].h, v[5].h, "同じ段に並ぶ物は一緒に低くなる");
        assert_eq!(holes(&v), 0, "{v:?}");
        // 数字は最小なので変わらない。推移（描き縮めるだけ）は明細より多く低くなる
        assert!(v[..4].iter().all(|r| r.h == 4));
        assert!(12 - v[6].h > 10 - v[7].h, "{v:?}");
        // 最小でも入らなければ、入る所まで低くして false
        let mut w = v.clone();
        assert!(!squeeze(&mut w, &mins, &elastic, 10));
        assert_eq!(depth(&w), 4 + 5 + 5 + 4);
    }

    /// 同じ大きさの物の所へ落とすと、入れ替わる（数字のパネルの並べ替えで、段を崩さない）。
    #[test]
    fn dropping_onto_a_same_size_panel_swaps_them() {
        let v = vec![r(0, 0, 6, 4), r(6, 0, 6, 4), r(12, 0, 6, 4), r(18, 0, 6, 4), r(0, 4, 24, 8)];
        let out = arrange(&v, &[(4, 4); 5], 0, r(12, 0, 6, 4));
        assert_eq!(out[0], r(12, 0, 6, 4));
        assert_eq!(out[2], r(0, 0, 6, 4), "当たった物は元の所へ");
        assert_eq!((out[1], out[3], out[4]), (v[1], v[3], v[4]), "ほかは動かない");
    }

    /// 下の物と入れ替えるには、その物より下まで引く（少し下げただけでは並びは変わらない）。
    #[test]
    fn dragging_below_swaps_and_a_small_nudge_snaps_back() {
        let v = vec![r(0, 0, 24, 4), r(0, 4, 24, 4)];
        assert_eq!(arrange(&v, &[(1, 1); 2], 0, r(0, 6, 24, 4)), vec![r(0, 4, 24, 4), r(0, 0, 24, 4)]);
        assert_eq!(arrange(&v, &[(1, 1); 2], 0, r(0, 2, 24, 4)), v);
    }

    /// 同じ帯の中で、幅の違う物の前へ引くと、帯の中で並べ替わる（ほかの帯は動かない。v0.11.0）。
    #[test]
    fn dragging_within_a_band_reorders_only_that_band() {
        let v = vec![r(0, 0, 24, 4), r(0, 4, 17, 8), r(17, 4, 7, 8), r(0, 12, 24, 6)];
        let out = arrange(&v, &[(4, 4); 4], 2, r(0, 4, 7, 8));
        assert_eq!(out, vec![r(0, 0, 24, 4), r(7, 4, 17, 8), r(0, 4, 7, 8), r(0, 12, 24, 6)]);
    }

    /// 入りきらない帯へ落とすと、帯の上に段を差し込み、帯は崩さない（v0.11.0）。
    #[test]
    fn dropping_into_a_full_band_inserts_a_row_above_it() {
        let v = vec![r(0, 0, 6, 4), r(6, 0, 6, 4), r(12, 0, 6, 4), r(18, 0, 6, 4), r(0, 4, 17, 8), r(17, 4, 7, 8)];
        let out = arrange(&v, &[(4, 4); 6], 0, r(2, 5, 6, 4));
        no_overlap(&out);
        assert_eq!((out[4].y, out[5].y), (out[4].y, out[4].y), "帯の 2 つは同じ段のまま");
        assert_eq!((out[4].x, out[4].w, out[5].x, out[5].w), (0, 17, 17, 7), "帯の形は変わらない");
        assert!(out[0].bottom() <= out[4].y && out[0].w == COLS, "落とした物は帯の上の、端から端までの段に: {out:?}");
    }

    #[test]
    fn resizing_pushes_the_neighbour_below_down() {
        let v = vec![r(0, 0, 12, 5), r(0, 5, 12, 5), r(12, 0, 12, 10)];
        let out = arrange(&v, &[(1, 1); 3], 0, r(0, 0, 12, 8));
        assert_eq!(out[1], r(0, 8, 12, 5));
        assert_eq!(out[2], v[2]);
    }

    /// 広げたとき、横に並んでいた物は同じ段の空いた幅へ縮めて残す（下へ押して横に穴を作らない）。
    /// 例: 1/3 の横棒と 2/3 の横棒の段で、左を 2/3 に広げる → 右は 1/3 に縮んで同じ段に残る。
    #[test]
    fn widening_keeps_the_neighbour_on_the_same_row() {
        let v = vec![r(0, 0, 8, 5), r(8, 0, 16, 5), r(0, 5, 24, 6)];
        let mins = [(5, 5), (5, 5), (8, 6)];
        assert_eq!(holes(&v), 0);
        let out = arrange(&v, &mins, 0, r(0, 0, 16, 10));
        no_overlap(&out);
        assert_eq!(out[1], r(16, 0, 8, 5), "右の物は右の空きに縮んで残る（縦には伸ばさない。中が空いたパネルになる）");
        assert_eq!(out[2], r(0, 10, 24, 6));
        // 前の決まり（下へ押す）だと、押された物の左に 8 列 × 5 段、広げた物の右に 8 列 × 10 段の穴が残っていた
        let pushed = vec![r(0, 0, 16, 10), r(8, 10, 16, 5), r(0, 15, 24, 6)];
        assert_eq!(holes(&pushed), 8 * 5 + 8 * 10);
        // 縮めた物の下（広げた物の方が高い分）の 8 列 × 5 段だけ
        assert_eq!(holes(&out), 8 * 5);
    }

    /// 空いた幅が最小の幅に足りなければ、今までどおり下へ押す。左に並んでいた物は左の空きへ。
    #[test]
    fn a_neighbour_too_narrow_to_fit_still_goes_below() {
        let v = vec![r(0, 0, 12, 5), r(12, 0, 12, 5)];
        let out = arrange(&v, &[(5, 5), (8, 5)], 0, r(0, 0, 20, 5));
        assert_eq!(out[1], r(12, 5, 12, 5), "4 列しか空かない（最小 8）ので下へ");
        let out = arrange(&v, &[(5, 5), (5, 5)], 1, r(12, 0, 12, 5).fit((1, 1)));
        assert_eq!(out, v, "大きさが同じなら何も変えない");
        let v = vec![r(0, 0, 8, 5), r(8, 0, 8, 5), r(16, 0, 8, 5)];
        let out = arrange(&v, &[(4, 4); 3], 1, r(8, 0, 12, 5));
        no_overlap(&out);
        assert_eq!((out[0], out[2]), (v[0], r(20, 0, 4, 5)), "右の物だけが縮む");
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

    /// 1 画面に収める: 段の高さを画面に合わせる。細かくなりすぎるなら収めない（下へ積む）。
    #[test]
    fn fitting_sizes_rows_to_the_screen_within_limits() {
        assert_eq!(fit_row(960.0, 30), Some(32.0));
        assert_eq!(fit_row(960.0, 36), Some(960.0 / 36.0));
        assert_eq!(fit_row(960.0, 40), None, "24px の段は細かすぎる（数字のパネルが切れる）");
        assert_eq!(fit_row(960.0, 20), Some(48.0), "少し少ないなら画面を埋める");
        assert_eq!(fit_row(960.0, 4), Some(FIT_MAX), "少ないパネルを縦長に伸ばしすぎない");
        assert_eq!(fit_row(960.0, 0), Some(ROW_PX));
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

    /// 空きを埋める: 伸ばして埋める（fill_holes）と、動かす・広げるときは上の空きへ移すだけ（arrange。人が決めた大きさは変えない）。
    #[test]
    fn holes_left_by_moves_are_filled() {
        // 横に 2 つ（高さ違い）と、その下に全幅。低い方の下に空き
        let mut v = vec![r(0, 0, 8, 6), r(8, 0, 16, 10), r(0, 10, 24, 5)];
        assert!(holes(&v) > 0);
        fill_holes(&mut v, None);
        assert_eq!(holes(&v), 0, "{v:?}");
        assert_eq!(v[0], r(0, 0, 8, 10), "低い方が下へ伸びる");
        // 全幅に広げた物の下へ押された 3 つ: 下の物が上の空きへ移る
        let rects = vec![r(0, 0, 12, 6), r(12, 0, 12, 6), r(0, 6, 8, 6), r(8, 6, 8, 9), r(16, 6, 8, 6)];
        let mins = vec![(4, 4); rects.len()];
        let out = arrange(&rects, &mins, 0, r(0, 0, 24, 6));
        assert_eq!(out[0], r(0, 0, 24, 6), "広げた物は動かない");
        // 押し下げたままなら 3 つの上に大きな空き。上へ移した後は、6 幅が入らない 4 列 × 6 段だけ（大きさは変えない）
        assert!(holes(&out) <= 4 * 6, "{out:?}");
        for (k, a) in out.iter().enumerate() {
            for b in &out[k + 1..] {
                assert!(!a.overlaps(b));
            }
        }
    }

    /// 縮めた分は横の物が使う（穴を残さない）。置いた物の横に端まで続く隙間が残るなら、置いた物を端まで伸ばす。
    #[test]
    fn shrinking_gives_the_room_to_the_neighbour_and_drops_snap_to_the_edge() {
        let rects = vec![r(0, 0, 16, 5), r(16, 0, 8, 5), r(0, 5, 24, 4)];
        let mins = vec![(4, 3); rects.len()];
        let out = arrange(&rects, &mins, 0, r(0, 0, 10, 5));
        assert_eq!(out[0], r(0, 0, 10, 5), "縮めた物はその大きさ");
        assert_eq!(out[1], r(10, 0, 14, 5), "横の物が縮めた分へ伸びる");
        assert_eq!(holes(&out), 0, "{out:?}");
        // 右の端に 2 列だけ残して置くと、端まで伸ばす（2 列の隙間は何も入らない）
        let rects = vec![r(0, 0, 12, 4), r(12, 0, 12, 4), r(0, 4, 24, 6)];
        let out = arrange(&rects, &mins, 0, r(10, 0, 12, 4));
        assert_eq!(holes(&out), 0, "{out:?}");
        for (k, a) in out.iter().enumerate() {
            for b in &out[k + 1..] {
                assert!(!a.overlaps(b), "{out:?}");
            }
        }
    }
}
