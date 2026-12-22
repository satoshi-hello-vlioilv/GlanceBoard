//! ガントチャート（gb_core::gantt::Gantt）を描く。
//!
//! 決め（docs/DESIGN.md 12 章「ガントチャート」）:
//! - 左に行の名前（設備など）、右に時の軸。行の高さは段の数で決まり、重なる棒は段を分けて見せる。
//! - 目盛りは選んだ単位（時刻〜年）。選んだ単位がパネルの幅に入りきらないときは、終わりの側から入る分だけ見せ、
//!   そう言う（細かすぎて読めない棒を並べない。全部を見るには期間を短くするか、目盛りを粗くする）。
//! - 棒の色は色分けの値ごと（ほかのパネルと同じ値は同じ色）。まだ続いている棒は淡く、右の端を開けて見せる。
//! - 表の最新の時刻に琥珀の線（今ここまで）。行の名前を押すと、その値でボード全体を絞る（ほかのパネルと同じ）。

use super::charts;
use super::cross::{faded, inks, legend};
use super::panel::label_width;
use crate::state::{Pan, state};
use crate::theme::{alpha, c, fs, pal, u};
use crate::widgets::{Ico, btn, icon, tip};
use gb_core::board::{Board, Panel};
use gb_core::gantt::{Bar, Gantt};
use gb_core::time::{self, Bucket};
use gpui::prelude::*;
use gpui::{AnyElement, Div, FontWeight, div, px, relative};
use std::rc::Rc;

/// 1 段の高さ（px）。
const LEVEL_H: f32 = 18.0;
/// 詰めたときの 1 段の高さの下限（px。棒が線にならない太さ）。
const LEVEL_MIN: f32 = 9.0;
/// 目盛り 1 つの最小の幅（px。これより細かいと、終わりの側から入る分だけ見せる）。
const UNIT_MIN: f32 = 14.0;
/// 軸の字の帯の高さ（px）。
const AXIS_H: f32 = 22.0;
/// 棒に字を書く最小の幅（px）。
const LABEL_MIN_PX: f32 = 44.0;

/// 目盛りの字が重ならない間隔（px）。
fn label_px(b: Bucket) -> f32 {
    match b {
        Bucket::Hour | Bucket::Shift8 => 76.0,
        Bucket::HalfMonth => 92.0,
        Bucket::Quarter | Bucket::Half => 100.0,
        Bucket::Year => 48.0,
        _ => 60.0,
    }
}

/// 見る範囲の区切りの始まり（範囲の頭の区切りから、終わりの手前まで。数が多すぎるときは打ち切る）。
fn ticks(b: Bucket, (lo, hi): (i64, i64)) -> Vec<i64> {
    let mut v = vec![];
    let mut t = b.floor(lo);
    while t < hi && v.len() < 20_000 {
        v.push(t);
        t = b.next(t);
    }
    v
}

/// 見せる窓。選んだ目盛りがパネルの幅に入りきらないときは、その一部だけ（左右へ送って見る）。
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub span: (i64, i64),
    pub cut: Option<Cut>,
}

/// 入りきらないときの窓の位置。
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// 全期間の区切りの始まり
    pub ticks: Rc<Vec<i64>>,
    /// 窓の終わり（区切りの番号。この番号の区切りは含まない）
    pub end: usize,
    /// 窓に入る区切りの数
    pub fit: usize,
}

impl Cut {
    pub fn at_start(&self) -> bool {
        self.end <= self.fit
    }
    pub fn at_end(&self) -> bool {
        self.end >= self.ticks.len()
    }
    /// 「前へ・次へ」で送る区切りの数（窓の 3/4。1/4 を重ねて、どこから続くかを見失わない）。
    pub fn page(&self) -> isize {
        (self.fit * 3 / 4).max(1) as isize
    }
    /// 今の終わり（from）から by 区切り送った窓の終わり（Pan.end の値。最新の側に着いたら None）。
    pub fn moved(&self, from: Option<i64>, by: isize) -> Option<i64> {
        let i = end_index(&self.ticks, self.fit, from) as isize + by;
        self.anchor(i.clamp(self.fit as isize, self.ticks.len() as isize) as usize)
    }
    /// 区切り i を真ん中にした窓の終わり（全体の帯を押したとき）。
    pub fn centered(&self, i: usize) -> Option<i64> {
        self.anchor((i + self.fit / 2).clamp(self.fit, self.ticks.len()))
    }
    fn anchor(&self, end: usize) -> Option<i64> {
        self.ticks.get(end).copied()
    }
}

/// 窓の終わりの時刻から、終わりの区切りの番号（入る数より前・全部より後にはしない）。
fn end_index(ticks: &[i64], fit: usize, end: Option<i64>) -> usize {
    end.map_or(ticks.len(), |t| ticks.partition_point(|&x| x < t)).clamp(fit.min(ticks.len()), ticks.len())
}

/// 見せる範囲。目盛りを選んでいて、その単位がパネルの幅に入りきらないなら、入る分だけの窓。
/// 窓の終わりは end（None なら最新の側）。終わりを時刻で持つので、目盛りを替えても同じ辺りを見せ続ける。
pub fn visible(g: &Gantt, chosen: bool, track_w: f32, end: Option<i64>) -> Window {
    let all = ticks(g.bucket, g.span);
    // 時刻の目盛りは 1 つを広めに取る（1 時間ほどの棒に、ロット番号などの字が入る幅）
    let unit_min = if g.bucket == Bucket::Hour { UNIT_MIN * 2.5 } else { UNIT_MIN };
    let fit = (track_w / unit_min).floor().max(1.0) as usize;
    if !chosen || all.len() <= fit {
        return Window { span: g.span, cut: None };
    }
    // 初め（最新の側）は、いちばん新しい時刻を含む区切りまで（その先の、まだ来ていない時間を空けて見せない）
    let end = end.or_else(|| g.latest.map(|l| g.bucket.next(g.bucket.floor(l))));
    let end = end_index(&all, fit, end);
    let span = (all[end - fit].max(g.span.0), all.get(end).copied().unwrap_or(g.span.1));
    Window { span, cut: Some(Cut { ticks: Rc::new(all), end, fit }) }
}

/// 全体の帯の升の数（多すぎると 1 升が細すぎて押せない）。
const STRIP_CELLS: usize = 120;

/// 全体の帯の升ごとの棒の数（升は区切りを等分。棒が重なる升を数える）。
fn density(g: &Gantt, ticks: &[i64], cells: usize) -> Vec<usize> {
    let n = ticks.len().max(1);
    let cell = |t: i64| ticks.partition_point(|&x| x <= t).saturating_sub(1) * cells / n;
    let mut v = vec![0; cells];
    for bar in g.lanes.iter().flat_map(|l| &l.bars) {
        let (a, z) = (cell(bar.from), cell(bar.to.max(bar.from)).min(cells - 1));
        v[a..=z].iter_mut().for_each(|n| *n += 1);
    }
    v
}

/// 棒の説明（指を乗せたとき）。
fn bar_tip(bar: &Bar, lane: &str, split: Option<(&str, String)>) -> String {
    let mut t = bar.label.clone().map(|l| format!("{l}\n")).unwrap_or_default();
    t.push_str(lane);
    if let Some((col, v)) = split {
        t.push_str(&format!("　{col}: {v}"));
    }
    let (a, z) = (time::format(bar.from), time::format(bar.to));
    let open = if bar.open { "（終了が空。最新の時刻まで）" } else { "" };
    t.push_str(&format!("\n{a} → {z}　{}{open}", time::span_words(bar.to - bar.from)));
    t
}

/// ガントチャート。width はパネルの外枠の幅（px）。
/// pan は左右へ送った所（目盛りが入りきらないときだけ使う）。
/// body_h: 中身の高さ（px）。行が入りきらないとき、下に何行あるかを言うのに使う。
pub fn gantt(p: &Panel, g: &Gantt, order: &[(String, usize)], b: &Board, size: (f32, f32), body_h: f32, pan: Pan) -> AnyElement {
    let (width, panel_h) = size;
    if g.lanes.is_empty() {
        let why = if g.bad > 0 {
            format!("この期間には描ける棒がありません（終了が開始より前の行が {} 行）", g.bad)
        } else {
            "この期間には、開始のある行がありません".into()
        };
        return charts::empty(&why).into_any_element();
    }
    let group = p.group.clone().unwrap_or_default();
    let split = p.split.clone().unwrap_or_default();
    let colors = inks(&g.keys, order);
    let names: Vec<String> = g.lanes.iter().map(|l| l.key.text(None)).collect();
    let label_w = label_width(&names).min(width * 0.3);
    // パネルの中の余白（左右 16px・枠 1px）と、名前と軸の間
    let track_w = (width - 34.0 - label_w - 10.0).max(80.0);
    // 目盛りを選んだとき、または棒が短くて自動で細かい目盛りになったときは、入る分だけの窓（左右へ送る）
    let windowed = p.bucket.is_some() || g.bucket < Bucket::auto(g.span.1 - g.span.0);
    let Window { span, cut } = visible(g, windowed, track_w, pan.end);
    let len = (span.1 - span.0).max(1) as f64;
    let frac = |t: i64| ((t - span.0) as f64 / len).clamp(0.0, 1.0) as f32;
    let all_ticks = ticks(g.bucket, span);
    let unit = track_w / all_ticks.len().max(1) as f32;
    let every = (label_px(g.bucket) / unit).ceil().max(1.0) as usize;
    let line_every = (6.0 / unit).ceil().max(1.0) as usize;
    // 粗い目盛りを選んで、棒が細かすぎて字も入らず、段が重なって粒の壁になるなら、棒の代わりに区切りごとの本数を濃さで見せる
    // （読めない棒を並べない。目盛りを細かくすると棒に戻る。v0.10.0 の 8 回目の評価）。
    // 目盛りが自動なら、いつも棒（ガントにしたら、まず棒が見える。9 回目の評価）。
    // 決めるのは全部の棒の長さで（送った所で描き方が変わらない）
    let dense = p.bucket.is_some() && is_dense(g, span, track_w);
    let cells = dense.then(|| counts(g, span, (track_w / CELL_PX).floor().max(1.0) as usize));

    // 軸の字（重ならない間隔ごと）
    let axis = div().relative().h(u(AXIS_H)).border_b_1().border_color(c(pal::LINE)).children(
        all_ticks.iter().enumerate().filter(|(i, t)| i % every == 0 && **t >= span.0).map(|(_, &t)| {
            let at = div().absolute().top_0().pl(u(3.)).text_size(u(fs::XS)).text_color(c(pal::SUB)).whitespace_nowrap();
            // 右の端に近い字は、右へそろえて切らない
            let f = frac(t);
            if f > 1.0 - label_px(g.bucket) / track_w { at.right(u(0.)) } else { at.left(relative(f)) }.child(g.bucket.label_of(t))
        }),
    );
    // 目盛りの縦線（行の後ろ）と、最新の時刻の線
    let grid = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .right_0()
        .children(all_ticks.iter().enumerate().filter(|(i, t)| i % line_every == 0 && **t > span.0).map(|(i, &t)| {
            div().absolute().top_0().bottom_0().left(relative(frac(t))).w(u(1.)).bg(if i % every == 0 {
                c(pal::LINE)
            } else {
                c(pal::LINE2)
            })
        }))
        .children(
            g.latest
                .filter(|l| *l > span.0 && *l < span.1)
                .map(|l| div().absolute().top_0().bottom_0().left(relative(frac(l))).w(u(2.)).bg(alpha(pal::PICK, 0.8))),
        );

    let room = body_h - if g.keys.is_empty() || dense { 0.0 } else { 26.0 } - if cut.is_some() { 58.0 } else { 0.0 } - AXIS_H - 22.0 - 24.0;
    // 段の高さは、行がまるごと入るよう LEVEL_MIN まで詰める（重なった棒の多い行が 1 つで中身を占め、ほかの行が隠れない。
    // 横棒と同じく、詰めて全部を見せ、それでも入らない分だけ「あと n 行」。v0.11.0）。詰めて字が入らない段では、字は吹き出しに
    let levels: f32 = g.lanes.iter().map(|l| l.levels as f32).sum::<f32>().max(1.0);
    let lh = ((room - 6.0 * g.lanes.len() as f32) / levels).clamp(LEVEL_MIN, LEVEL_H);
    let labels = lh >= 15.0;
    let row_h = |levels: u16| if dense { DENSE_H } else { levels as f32 * lh + 6.0 };
    let lane_names = div().flex_none().w(u(label_w)).flex().flex_col().children(g.lanes.iter().enumerate().map(|(i, lane)| {
        let name = names[i].clone();
        let picked = lane.key.is_value() && b.is_picked(&group, &name);
        let soft = faded(b, &group, &lane.key) && !picked;
        let row = div()
            .id(("glane", p.id * 1000 + i as u64))
            .h(u(row_h(lane.levels)))
            .flex()
            // 名前は行の上にそろえる（行が高いと真ん中の名前が下の端で切れて読めない。行の頭の 1 段目と並ぶ）
            .items_start()
            .pt(u(4.))
            .pr(u(6.))
            .border_b_1()
            .border_color(c(pal::LINE2))
            .text_size(u(fs::SM))
            .text_color(c(if picked {
                pal::PICK_INK
            } else if soft {
                pal::FAINT
            } else {
                pal::TXT
            }))
            .when(picked, |d| d.font_weight(FontWeight::SEMIBOLD))
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .child(name.clone());
        if p.group.is_some() && lane.key.is_value() {
            let (col, val) = (group.clone(), name.clone());
            row.cursor_pointer()
                .hover(|s| s.bg(alpha(pal::ACC, 0.06)))
                .tooltip(tip(if picked {
                    format!("「{name}」の絞り込みを外す")
                } else {
                    format!("「{name}」でボード全体を絞る")
                }))
                .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.toggle_value(&col, &val, cx)))
                .into_any_element()
        } else {
            row.into_any_element()
        }
    }));

    let lanes = g.lanes.iter().enumerate().map(|(i, lane)| {
        let soft_lane = faded(b, &group, &lane.key) && !(lane.key.is_value() && b.is_picked(&group, &names[i]));
        if let Some((n_cells, top, counts)) = &cells {
            return dense_lane(p.id, i, &names[i], &counts[i], *top, *n_cells, span, soft_lane).into_any_element();
        }
        div()
            .relative()
            .h(u(row_h(lane.levels)))
            .border_b_1()
            .border_color(c(pal::LINE2))
            .children(lane.bars.iter().enumerate().filter(|(_, bar)| bar.to > span.0 && bar.from < span.1).map(|(j, bar)| {
                let key = g.keys.get(bar.color as usize);
                let ink = colors.get(bar.color as usize).copied().unwrap_or(pal::DATA);
                let soft = soft_lane || key.is_some_and(|k| faded(b, &split, k));
                let (l, r) = (frac(bar.from.max(span.0)), frac(bar.to.min(span.1)));
                let w_px = (r - l) * track_w;
                let split_word = key.map(|k| (split.as_str(), k.text(None)));
                div()
                    .id(("gbar", (p.id * 1000 + i as u64) * 10_000 + j as u64))
                    .absolute()
                    .left(relative(l))
                    .w(relative((r - l).max(0.0)))
                    .min_w(u(2.))
                    .top(u(bar.level as f32 * lh + 4.))
                    .h(u(lh - 3.))
                    .rounded(u(3.))
                    .when(bar.open, |d| d.rounded_r(u(0.)))
                    .bg(if soft {
                        alpha(ink, 0.22)
                    } else if bar.open {
                        alpha(ink, 0.55)
                    } else {
                        c(ink)
                    })
                    .overflow_hidden()
                    .px(u(4.))
                    .text_size(u(fs::XS))
                    .line_height(u(lh - 3.))
                    .text_color(c(pal::PANE))
                    .whitespace_nowrap()
                    // 入らない字は「…」で切る（途中で黙って切れると、別のロット番号に読める）
                    .text_ellipsis()
                    .when_some(bar.label.clone().filter(|_| labels && w_px >= LABEL_MIN_PX), |d, t| d.child(t))
                    .tooltip(tip(bar_tip(bar, &names[i], split_word.filter(|_| p.split.is_some()))))
            }))
            .into_any_element()
    });
    let track = div().flex_1().min_w_0().flex().flex_col().child(div().relative().child(grid).children(lanes));
    // 目盛りの字は、行を縦に送っても残す（送った行がいつの事か分からなくならない）
    let header = div().flex().flex_none().gap(u(10.)).child(div().flex_none().w(u(label_w))).child(div().flex_1().min_w_0().child(axis));

    let mut note = vec![];
    // 行は、まるごと入るだけ見せる（下の端で棒が半分に切れない）。入らない行は「あと n 行を見る」で伸ばす
    let heights: Vec<f32> = g.lanes.iter().map(|l| row_h(l.levels)).collect();
    let (mut shown_h, mut shown) = (0.0, 0);
    for h in &heights {
        if shown > 0 && shown_h + h > room {
            break;
        }
        shown_h += h;
        shown += 1;
    }
    let hidden = g.lanes.len() - shown;
    let more = (hidden > 0).then(|| {
        let rest_px: f32 = heights[shown..].iter().sum();
        super::panel::more_button("gantt-more", p.id, hidden, "行", (rest_px / super::panel::px_per_row(p, panel_h)).ceil() as u16, 20.0)
    });
    if dense {
        note.push("棒が細かいので、区切りごとの本数を濃さで見せています（目盛りを細かくすると棒で見られます）".to_string());
    }
    if g.rest_lanes > 0 {
        note.push(format!("棒の多い {} 行（ほか {} 行は省いた）", g.lanes.len(), g.rest_lanes));
    }
    if g.drawn < g.items {
        note.push(format!("{} 本のうち早い {} 本", gb_core::fmt::grouped(g.items as f64, 0), gb_core::fmt::grouped(g.drawn as f64, 0)));
    }
    if g.open > 0 {
        note.push(format!("続いている {} 本は淡く", g.open));
    }
    if g.bad > 0 {
        note.push(format!("終了が開始より前の {} 行は描いていません", g.bad));
    }
    let foot: Option<Div> =
        (!note.is_empty()).then(|| div().pt(u(6.)).text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(note.join(" · ")));
    let body = div().id(("gantt-body", p.id)).flex().gap(u(10.)).child(lane_names).child(track);
    div()
        .flex()
        .flex_col()
        .size_full()
        .when(!g.keys.is_empty() && !dense, |d| d.child(legend(p, &g.keys, &colors, None, b)))
        .children(cut.as_ref().map(|k| nav(p.id, g, k, span, label_w).on_scroll(wheel(p.id, k, unit))))
        .child(header)
        .child(
            div()
                .id(("gantt", p.id))
                .when(more.is_some(), |d| d.flex_none().h(u(shown_h)))
                .when(more.is_none(), |d| d.flex_1())
                .min_h_0()
                .overflow_y_scroll()
                .child(match &cut {
                    // 送れるときは、横のホイールで送る（縦のホイールは行を送る。中の物が先に受ける）
                    Some(k) => body.on_scroll(wheel(p.id, k, unit)),
                    None => body,
                }),
        )
        .children(more)
        .children(foot)
        .into_any_element()
}

/// 本数で見せるときの、1 区切りの幅（px）と行の高さ（px）。
const CELL_PX: f32 = 26.0;
const DENSE_H: f32 = 30.0;

/// 棒の真ん中の太さ（今の目盛りの尺で、全部の棒から）が字の入らない細さで、しかも段が 4 つ以上重なる行がある（粒の壁になる）。
fn is_dense(g: &Gantt, span: (i64, i64), track_w: f32) -> bool {
    let len = (span.1 - span.0).max(1) as f32;
    let widths: Vec<f32> = g.lanes.iter().flat_map(|l| &l.bars).map(|b| (b.to - b.from).max(0) as f32 / len * track_w).collect();
    if widths.is_empty() {
        return false;
    }
    let mut sorted = widths;
    sorted.sort_by(f32::total_cmp);
    sorted[sorted.len() / 2] < LABEL_MIN_PX && g.lanes.iter().any(|l| l.levels >= 4)
}

/// 行ごと・区切りごとに、そこにかかる棒の数（区切りの数・いちばん多い数・行ごとの数）。
fn counts(g: &Gantt, span: (i64, i64), n: usize) -> (usize, usize, Vec<Vec<usize>>) {
    let step = ((span.1 - span.0) as f64 / n as f64).max(1.0);
    let cell = |t: i64| (((t - span.0) as f64 / step).floor().max(0.0) as usize).min(n - 1);
    let rows: Vec<Vec<usize>> = g
        .lanes
        .iter()
        .map(|l| {
            let mut v = vec![0; n];
            for b in l.bars.iter().filter(|b| b.to > span.0 && b.from < span.1) {
                // 終わりは含まない（ちょうど区切りで終わる棒を、次の区切りに数えない）
                for c in &mut v[cell(b.from.max(span.0))..=cell((b.to - 1).min(span.1 - 1))] {
                    *c += 1;
                }
            }
            v
        })
        .collect();
    let top = rows.iter().flatten().copied().max().unwrap_or(0).max(1);
    (n, top, rows)
}

/// 本数で見せる行: 区切りごとの升を、多いほど濃く。数は升に書き、指を乗せると、いつ・何本かを出す。
#[allow(clippy::too_many_arguments)]
fn dense_lane(
    pid: u64,
    i: usize,
    name: &str,
    counts: &[usize],
    top: usize,
    n: usize,
    span: (i64, i64),
    soft: bool,
) -> impl IntoElement + use<> {
    let step = (span.1 - span.0) as f64 / n as f64;
    div().relative().h(u(DENSE_H)).border_b_1().border_color(c(pal::LINE2)).children(
        counts.iter().enumerate().filter(|(_, k)| **k > 0).map(move |(k, &cnt)| {
            let share = cnt as f32 / top as f32;
            let a = if soft { 0.06 + 0.2 * share } else { 0.12 + 0.78 * share };
            let (from, to) = (span.0 + (k as f64 * step) as i64, span.0 + ((k + 1) as f64 * step) as i64);
            div()
                .id(("gcell", (pid * 1000 + i as u64) * 10_000 + k as u64))
                .absolute()
                .left(relative(k as f32 / n as f32))
                .w(relative(1.0 / n as f32))
                .top(u(4.))
                .bottom(u(4.))
                .px(u(1.))
                .child(
                    div()
                        .size_full()
                        .rounded(u(3.))
                        .bg(alpha(pal::DATA, a))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(u(fs::XS))
                        .text_color(c(if a > 0.5 { pal::PANE } else { pal::TXT }))
                        .child(cnt.to_string()),
                )
                .tooltip(tip(format!("{name} · {}: {cnt} 本", time::date_span(from, to - 1))))
        }),
    )
}

/// 左右へ送る帯: 「◀ 前へ・次へ ▶」と見ている所の字・「最新へ」、その下に全期間の帯（棒の多さと、今見ている所の枠）。
/// 全期間のどこを見ているかが一目で分かり（見失わない）、帯を押せばそこへ飛ぶ（送る回数を数えない）。
fn nav(id: u64, g: &Gantt, k: &Cut, span: (i64, i64), label_w: f32) -> gpui::Stateful<Div> {
    let t = &k.ticks;
    let (first, last) = (t[k.end - k.fit], t[k.end - 1]);
    let go = |key: &'static str, label: (Option<Ico>, &'static str, Option<Ico>), off: bool, by: isize, hint: &'static str| {
        let k = k.clone();
        let face = div()
            .flex()
            .items_center()
            .gap(u(4.))
            .children(label.0.map(|i| icon(i, 14.)))
            .child(label.1)
            .children(label.2.map(|i| icon(i, 14.)));
        btn((key, id), face).h(u(24.)).text_size(u(fs::SM)).tooltip(tip(hint)).when(off, |d| d.opacity(0.4).cursor_default()).when(
            !off,
            |d| {
                d.on_click(move |_, _, cx| {
                    let s = state(cx);
                    let from = s.read(cx).pans.get(&id).copied().unwrap_or_default().end;
                    let end = k.moved(from, by);
                    s.update(cx, |s, cx| s.set_pan(id, Pan { end, rest: 0.0 }, cx));
                })
            },
        )
    };
    let page = k.page();
    let row = div()
        .flex()
        .items_center()
        .gap(u(6.))
        .child(go("gprev", (Some(Ico::Prev), "前へ", None), k.at_start(), -page, "前（古い側）へ送る"))
        .child(go("gnext", (None, "次へ", Some(Ico::Next)), k.at_end(), page, "次（新しい側）へ送る"))
        .child(
            div()
                .pl(u(4.))
                .text_size(u(fs::SM))
                .text_color(c(pal::TXT))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .child(format!("{} 〜 {}", g.bucket.label_of(first), g.bucket.label_of(last))),
        )
        .child(
            // 送り方（ホイール）は吹き出しに（狭い窓で字が切れない。v0.11.0 の評価）
            div()
                .id("gspan")
                .text_size(u(fs::XS))
                .text_color(c(pal::FAINT))
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .min_w_0()
                .flex_1()
                .tooltip(crate::widgets::tip("横のホイール・Shift＋ホイール・「前へ」「次へ」で送れます"))
                .child(format!("{}分を表示（全 {}）", time::span_words(span.1 - span.0), time::span_words(g.span.1 - g.span.0))),
        )
        .when(!k.at_end(), |d| {
            d.child(go("glatest", (None, "最新へ", Some(Ico::Latest)), false, t.len() as isize, "いちばん新しい所へ戻る"))
        });
    // 全期間の帯
    let cells = t.len().min(STRIP_CELLS);
    let dense = density(g, t, cells);
    let top = dense.iter().copied().max().unwrap_or(0).max(1) as f32;
    let n = t.len() as f32;
    let strip = div()
        .relative()
        .flex_1()
        .h(u(18.))
        .rounded(u(4.))
        .bg(c(pal::LINE2))
        .flex()
        .items_end()
        .overflow_hidden()
        .children(dense.iter().enumerate().map(|(j, &d)| {
            let mid = (j * t.len() + t.len() / 2) / cells;
            let k = k.clone();
            div()
                .id(("gcell", id * 1000 + j as u64))
                .flex_1()
                .h_full()
                .flex()
                .items_end()
                .cursor_pointer()
                .hover(|s| s.bg(alpha(pal::ACC, 0.10)))
                .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.set_pan(id, Pan { end: k.centered(mid), rest: 0.0 }, cx)))
                .child(div().w_full().h(relative(d as f32 / top)).bg(alpha(pal::DATA, 0.35)))
        }))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative((k.end - k.fit) as f32 / n))
                .w(relative(k.fit as f32 / n))
                .min_w(u(3.))
                .rounded(u(4.))
                .border_2()
                .border_color(c(pal::ACC))
                .bg(alpha(pal::ACC, 0.10)),
        );
    div().id(("gnav", id)).flex().flex_col().gap(u(4.)).pb(u(6.)).child(row).child(
        div()
            .flex()
            .gap(u(10.))
            .items_center()
            .child(div().flex_none().w(u(label_w)).text_size(u(fs::XS)).text_color(c(pal::FAINT)).child("全期間"))
            .child(strip.id(("gstrip", id)).tooltip(tip("全期間の棒の多さ。押した所へ飛びます（枠が今見ている所）"))),
    )
}

/// 横のホイール（板なら横へなでる・Shift＋ホイール）で窓を送る。unit は区切り 1 つの幅（px）。
/// 少しずつ動く板でも送れるよう、区切りに満たない分は貯めておく。縦だけのホイールは行を送るので受けない。
fn wheel(id: u64, k: &Cut, unit: f32) -> impl Fn(&gpui::ScrollEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    let k = k.clone();
    move |e, _, cx| {
        let d = e.delta.pixel_delta(px(unit));
        let (dx, dy) = (f32::from(d.x), f32::from(d.y));
        let along = if dx.abs() > dy.abs() {
            dx
        } else if e.modifiers.shift {
            dy
        } else {
            return;
        };
        cx.stop_propagation();
        let s = state(cx);
        let pan = s.read(cx).pans.get(&id).copied().unwrap_or_default();
        // 指（中身）を左へ動かす・ホイールを下へ回すと、新しい側へ
        let (by, rest) = step(pan.rest - along, unit);
        let end = if by == 0 { pan.end } else { k.moved(pan.end, by) };
        s.update(cx, |s, cx| s.set_pan(id, Pan { end, rest }, cx));
    }
}

/// 貯めた px を区切りの数と残りに分ける。
fn step(total: f32, unit: f32) -> (isize, f32) {
    let by = (total / unit.max(1.0)).trunc();
    (by as isize, total - by * unit.max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_core::gantt::Lane;
    use gb_core::query::Key;
    use gb_core::time::{DAY, HOUR, parse};

    fn g(bucket: Bucket, days: i64) -> Gantt {
        let a = parse("2026-10-01").unwrap();
        Gantt {
            lanes: vec![Lane { key: Key::Text("A".into()), bars: vec![], levels: 1 }],
            keys: vec![],
            span: (a, a + days * DAY),
            bucket,
            items: 0,
            drawn: 0,
            open: 0,
            bad: 0,
            rest_lanes: 0,
            latest: None,
        }
    }

    /// 選んだ目盛りが幅に入るなら全部。入らなければ、入る分だけの窓（初めは最新の側。読めない細さにしない）。
    #[test]
    fn a_fine_scale_shows_the_latest_part_that_fits() {
        let day = g(Bucket::Day, 30);
        assert_eq!(visible(&day, true, 800.0, None), Window { span: day.span, cut: None }, "30 日 × 14px = 420px は 800px に入る");
        let hour = g(Bucket::Hour, 30);
        let w = visible(&hour, true, 700.0, None);
        let k = w.cut.clone().unwrap();
        // 時刻の目盛りは 1 つ 35px（14px × 2.5）: 700px に 20 時間
        assert_eq!((k.fit, k.end, k.ticks.len()), (20, 720, 720));
        assert_eq!(w.span.1, hour.span.1, "終わりはそのまま");
        assert_eq!(w.span.1 - w.span.0, 20 * HOUR);
        assert!(k.at_end() && !k.at_start());
        assert_eq!(visible(&hour, false, 700.0, None).cut, None, "自動の目盛りは切らない");
        // どの目盛りも、区切りは範囲の中で順に並ぶ
        for b in Bucket::ALL {
            let t = ticks(b, g(b, 400).span);
            assert!(!t.is_empty() && t.windows(2).all(|w| w[0] < w[1]), "{b:?}");
        }
    }

    /// 左右へ送る: 前へ・次へは窓の 3/4（1/4 を重ねる）。端より先へは行かない。最新に着いたら「最新の側」に戻る。
    /// 終わりを時刻で持つので、目盛りを替えても同じ辺りを見せる。
    #[test]
    fn paging_moves_by_most_of_a_window_and_stops_at_the_ends() {
        let hour = g(Bucket::Hour, 30);
        let k = visible(&hour, true, 700.0, None).cut.unwrap();
        assert_eq!(k.page(), 15);
        // 前へ 2 回
        let back = k.moved(k.moved(None, -k.page()), -k.page());
        let w = visible(&hour, true, 700.0, back);
        let k2 = w.cut.clone().unwrap();
        assert_eq!(k2.end, 720 - 30);
        assert_eq!(w.span, (hour.span.0 + (720 - 30 - 20) * HOUR, hour.span.0 + (720 - 30) * HOUR));
        // 前の窓と 1/4 は重なる（どこから続くかが分かる）
        let prev = visible(&hour, true, 700.0, k.moved(None, -k.page())).span;
        assert!(prev.0 < w.span.1 && w.span.1 - prev.0 == 5 * HOUR);
        // 端: 古い側はそれ以上行かない。新しい側の端は None（最新の側 = 読み直して増えた分にもついていく）
        let far = k.moved(None, -10_000);
        assert!(visible(&hour, true, 700.0, far).cut.unwrap().at_start());
        assert_eq!(k.moved(back, 10_000), None);
        // 帯を押した所が真ん中になる
        let mid = visible(&hour, true, 700.0, k.centered(100)).cut.unwrap();
        assert_eq!(mid.end - mid.fit / 2, 100);
        // 目盛りを 8 時間に替えても、窓の終わりは同じ時刻の辺り（その区切りの終わりまで）
        let s8 = visible(&g(Bucket::Shift8, 30), true, 300.0, back);
        assert!(s8.cut.is_some());
        assert!((0..8 * HOUR).contains(&(s8.span.1 - w.span.1)), "{:?} {:?}", s8.span, w.span);
    }

    /// ホイールの端数は貯め、区切り 1 つ分ごとに送る（小刻みな板でも送れる）。全期間の帯は棒の多さを升ごとに数える。
    #[test]
    fn small_wheel_steps_add_up_and_the_strip_counts_bars() {
        assert_eq!(step(5.0, 14.0), (0, 5.0));
        assert_eq!(step(-30.0, 14.0), (-2, -2.0));
        let (by, rest) = step(5.0 + 5.0 + 5.0, 14.0);
        assert_eq!((by, rest), (1, 1.0));
        let mut x = g(Bucket::Day, 10);
        let a = x.span.0;
        x.lanes[0].bars = vec![
            Bar { from: a, to: a + 2 * DAY, open: false, level: 0, color: 0, label: None },
            Bar { from: a + DAY, to: a + DAY + HOUR, open: false, level: 1, color: 0, label: None },
        ];
        let t = ticks(Bucket::Day, x.span);
        assert_eq!(density(&x, &t, 10), vec![1, 2, 1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(density(&x, &t, 5), vec![2, 1, 0, 0, 0]);
    }

    /// 細かすぎる棒は本数で見せる: 区切りにかかる棒を数え、ちょうど区切りで終わる棒は次の区切りに数えない。
    #[test]
    fn dense_bars_are_counted_per_cell() {
        let a = parse("2026-10-01").unwrap();
        let bar = |from: i64, to: i64, level: u16| Bar { from, to, open: false, level, color: 0, label: None };
        let mut x = g(Bucket::Week, 4);
        x.span = (a, a + 4 * DAY);
        x.lanes[0].bars = vec![bar(a, a + DAY, 0), bar(a + HOUR, a + 2 * HOUR, 1), bar(a + 3 * DAY, a + 4 * DAY, 0)];
        x.lanes[0].levels = 4;
        let (n, top, rows) = counts(&x, x.span, 4);
        assert_eq!((n, top), (4, 2));
        assert_eq!(rows[0], vec![2, 0, 0, 1]);
        assert!(is_dense(&x, x.span, 40.0), "細い棒が多く段が重なる");
        assert!(!is_dense(&x, x.span, 4000.0), "字が入る太さなら棒のまま");
    }
}
