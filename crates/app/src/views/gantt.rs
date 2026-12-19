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
use crate::state::state;
use crate::theme::{alpha, c, fs, pal, u};
use crate::widgets::tip;
use gb_core::board::{Board, Panel};
use gb_core::gantt::{Bar, Gantt};
use gb_core::time::{self, Bucket};
use gpui::prelude::*;
use gpui::{AnyElement, Div, FontWeight, div, relative};

/// 1 段の高さ（px）。
const LEVEL_H: f32 = 18.0;
/// 目盛り 1 つの最小の幅（px。これより細かいと、終わりの側から入る分だけ見せる）。
const UNIT_MIN: f32 = 14.0;
/// 軸の字の帯の高さ（px）。
const AXIS_H: f32 = 22.0;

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

/// 見せる範囲。目盛りを選んでいて、その単位がパネルの幅に入りきらないなら、終わりの側から入る分だけ（と、その単位の数）。
pub fn visible(g: &Gantt, chosen: bool, track_w: f32) -> ((i64, i64), Option<usize>) {
    let all = ticks(g.bucket, g.span);
    let fit = (track_w / UNIT_MIN).floor().max(1.0) as usize;
    if !chosen || all.len() <= fit {
        return (g.span, None);
    }
    let from = all[all.len() - fit];
    ((from.max(g.span.0), g.span.1), Some(fit))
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
pub fn gantt(p: &Panel, g: &Gantt, order: &[(String, usize)], b: &Board, width: f32) -> AnyElement {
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
    let (span, cut) = visible(g, p.bucket.is_some(), track_w);
    let len = (span.1 - span.0).max(1) as f64;
    let frac = |t: i64| ((t - span.0) as f64 / len).clamp(0.0, 1.0) as f32;
    let all_ticks = ticks(g.bucket, span);
    let unit = track_w / all_ticks.len().max(1) as f32;
    let every = (label_px(g.bucket) / unit).ceil().max(1.0) as usize;
    let line_every = (6.0 / unit).ceil().max(1.0) as usize;

    // 軸の字（重ならない間隔ごと）
    let axis = div().relative().h(u(AXIS_H)).border_b_1().border_color(c(pal::LINE)).children(
        all_ticks.iter().enumerate().filter(|(i, t)| i % every == 0 && **t >= span.0).map(|(_, &t)| {
            div()
                .absolute()
                .left(relative(frac(t)))
                .top_0()
                .pl(u(3.))
                .text_size(u(fs::XS))
                .text_color(c(pal::SUB))
                .whitespace_nowrap()
                .child(g.bucket.label_of(t))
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

    let row_h = |levels: u16| levels as f32 * LEVEL_H + 6.0;
    let lane_names = div().flex_none().w(u(label_w)).flex().flex_col().child(div().h(u(AXIS_H))).children(g.lanes.iter().enumerate().map(
        |(i, lane)| {
            let name = names[i].clone();
            let picked = lane.key.is_value() && b.is_picked(&group, &name);
            let soft = faded(b, &group, &lane.key) && !picked;
            let row = div()
                .id(("glane", p.id * 1000 + i as u64))
                .h(u(row_h(lane.levels)))
                .flex()
                .items_center()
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
        },
    ));

    let lanes = g.lanes.iter().enumerate().map(|(i, lane)| {
        let soft_lane = faded(b, &group, &lane.key) && !(lane.key.is_value() && b.is_picked(&group, &names[i]));
        div().relative().h(u(row_h(lane.levels))).border_b_1().border_color(c(pal::LINE2)).children(
            lane.bars.iter().enumerate().filter(|(_, bar)| bar.to > span.0 && bar.from < span.1).map(|(j, bar)| {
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
                    .top(u(bar.level as f32 * LEVEL_H + 4.))
                    .h(u(LEVEL_H - 3.))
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
                    .line_height(u(LEVEL_H - 3.))
                    .text_color(c(pal::PANE))
                    .whitespace_nowrap()
                    .when_some(bar.label.clone().filter(|_| w_px >= 44.0), |d, t| d.child(t))
                    .tooltip(tip(bar_tip(bar, &names[i], split_word.filter(|_| p.split.is_some()))))
            }),
        )
    });
    let track = div().flex_1().min_w_0().flex().flex_col().child(axis).child(div().relative().child(grid).children(lanes));

    let mut note = vec![];
    if let Some(n) = cut {
        note.push(format!(
            "目盛りが細かいので、終わりの {n} {}を見せています（全部は期間を短くするか、目盛りを粗く）",
            g.bucket.scale_label()
        ));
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
    div()
        .flex()
        .flex_col()
        .size_full()
        .when(!g.keys.is_empty(), |d| d.child(legend(p, &g.keys, &colors, None, b)))
        .child(
            div().id(("gantt", p.id)).flex_1().min_h_0().overflow_y_scroll().child(div().flex().gap(u(10.)).child(lane_names).child(track)),
        )
        .children(foot)
        .into_any_element()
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

    /// 選んだ目盛りが幅に入るなら全部。入らなければ、終わりの側から入る分だけ（読めない細さにしない）。
    #[test]
    fn a_fine_scale_shows_the_latest_part_that_fits() {
        let day = g(Bucket::Day, 30);
        assert_eq!(visible(&day, true, 800.0), (day.span, None), "30 日 × 14px = 420px は 800px に入る");
        let hour = g(Bucket::Hour, 30);
        let (span, cut) = visible(&hour, true, 700.0);
        assert_eq!(cut, Some(50));
        assert_eq!(span.1, hour.span.1, "終わりはそのまま");
        assert_eq!(span.1 - span.0, 50 * HOUR);
        assert_eq!(visible(&hour, false, 700.0).1, None, "自動の目盛りは切らない");
        // どの目盛りも、区切りは範囲の中で順に並ぶ
        for b in Bucket::ALL {
            let t = ticks(b, g(b, 400).span);
            assert!(!t.is_empty() && t.windows(2).all(|w| w[0] < w[1]), "{b:?}");
        }
    }
}
