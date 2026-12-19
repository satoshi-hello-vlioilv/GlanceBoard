//! 複合グラフ（gb_core::eval::Combo）を描く: 棒（色分けなら積み上げ）に、ほかの数え方の線を重ねる。
//!
//! 決め（docs/DESIGN.md 13 章「複合グラフ」）:
//! - 棒は左の目盛り。線は、棒と同じ単位で桁も近ければ左、違えば右の目盛り（割合・累積比率は右）。
//!   右の目盛りは左と同じ高さに区切りを並べる（横の線を 2 組引かない）。右で読む線が 1 本なら、右の目盛りの字をその線の色にする。
//! - 線の色は棒の色（色分けの 6 色）と別の 3 色（濃い灰・こげ茶・青）。線は点の印つきで、形でも棒と見分けられる。
//! - 凡例は「■ 棒」と「━● 線」を形で分け、右で読む線には「右」と添える。積み上げの値を押すと、その値で絞る（ほかと同じ）。
//! - 横が項目なら名前を全部、時なら多くて 6 つ。どの区切りも、指を乗せれば棒の内訳と線の値を出す。

use super::charts::{self, AXIS_W, aligned_ticks, grid_lines, paint_columns, paint_line, tick_frac, ticks, value_text};
use super::cross::{faded, inks, legend};
use super::panel::unit;
use crate::theme::{alpha, c, fs, pal, u};
use crate::widgets::tip;
use gb_core::board::{Board, Panel};
use gb_core::eval::Combo;
use gpui::prelude::*;
use gpui::{AnyElement, Div, SharedString, canvas, div, relative};

/// 線の色（棒の色分けの色と重ならない。白地で字にしても読める濃さ）。
pub const LINE_INKS: [u32; 3] = [0x1f2937, 0xb45309, 0x0369a1];

/// 目盛り 1 組（上端・区切り）。
type Scale = (f64, Vec<f64>);

/// 左と右の目盛り。左は棒の積み上げの高さと左で読む線、右は右で読む線（無ければ None）。
fn scales(x: &Combo) -> (Scale, Option<Scale>) {
    let n = x.keys.len();
    let mut left: Vec<f64> = (0..n).map(|i| x.bars.iter().map(|b| b[i].unwrap_or(0.0).max(0.0)).sum()).collect();
    left.extend(x.lines.iter().filter(|l| !l.right).flat_map(|l| l.values.iter().flatten().copied()));
    let l = ticks(&left, x.bar_ratio);
    let right: Vec<&gb_core::eval::ComboLine> = x.lines.iter().filter(|l| l.right).collect();
    let r = (!right.is_empty()).then(|| {
        let max = right.iter().flat_map(|l| l.values.iter().flatten().copied()).fold(0.0f64, f64::max);
        aligned_ticks(max, right.iter().all(|l| l.ratio), l.1.len() - 1)
    });
    (l, r)
}

/// 目盛りの字の列（left: 左なら右寄せ・右なら左寄せ）。
/// plot_h: 描く所の高さ（px、だいたい）。字が重なるなら間引く（左右で同じ間引き方になる: 区切りの数が同じ）。
fn axis(tops: &Scale, ratio: bool, left: bool, ink: u32, plot_h: f32) -> Div {
    let (top, tick) = tops;
    let every = charts::label_every(tick.len(), plot_h);
    div().relative().w(u(AXIS_W)).h_full().flex_none().children(tick.iter().step_by(every).map(|&v| {
        let at = div()
            .absolute()
            .top(relative((1.0 - v / top) as f32))
            .mt(u(-8.))
            .text_size(u(fs::XS))
            .text_color(c(ink))
            .whitespace_nowrap()
            .child(value_text(Some(v), ratio));
        if left { at.right(u(8.)) } else { at.left(u(8.)) }
    }))
}

/// 凡例: 棒（色分けなら値ごと、押して絞る）と線（形と「右」）。
fn key(p: &Panel, x: &Combo, bar_inks: &[u32], b: &Board) -> Div {
    let bars = if x.parts.is_empty() {
        div()
            .flex()
            .flex_wrap()
            .gap_x(u(12.))
            .gap_y(u(2.))
            .pb(u(6.))
            .child(item(div().size(u(10.)).rounded(u(2.)).bg(c(pal::DATA)), p.measure.label()))
    } else {
        legend(p, &x.parts, bar_inks, None, b)
    };
    bars.children(x.lines.iter().enumerate().map(|(j, l)| {
        let ink = LINE_INKS[j % LINE_INKS.len()];
        let mark = div()
            .relative()
            .w(u(18.))
            .h(u(10.))
            .child(div().absolute().left_0().right_0().top(u(4.)).h(u(2.)).bg(c(ink)))
            .child(div().absolute().left(u(5.)).top(u(1.)).size(u(8.)).rounded(u(4.)).border_2().border_color(c(ink)).bg(c(pal::PANE)));
        let side = if l.right { "（右）" } else { "" };
        item(mark, format!("{}{side}", l.name))
    }))
}

fn item(mark: Div, name: String) -> Div {
    div().flex().items_center().gap(u(5.)).px(u(3.)).text_size(u(fs::XS)).text_color(c(pal::SUB)).child(mark.flex_none()).child(name)
}

/// 複合グラフ。
pub fn combo(p: &Panel, x: &Combo, order: &[(String, usize)], b: &Board, body_h: f32) -> AnyElement {
    // 凡例・横の目盛り・上の余白を除いた、描く所の高さ（だいたい）
    let plot_h = body_h - 56.0;
    let n = x.keys.len();
    if n == 0 {
        return charts::empty("この期間にはデータがありません").into_any_element();
    }
    let split = p.split.clone().unwrap_or_default();
    let bar_inks = if x.parts.is_empty() { vec![pal::DATA] } else { inks(&x.parts, order) };
    let ((ltop, ltick), right) = scales(x);
    let fracs = tick_frac(ltop, &ltick);
    let partial = x.through.is_some();
    let soft_of = |j: usize| x.parts.get(j).is_some_and(|k| faded(b, &split, k));
    let columns: Vec<(Vec<Option<f64>>, gpui::Hsla)> =
        x.bars.iter().enumerate().map(|(j, v)| (v.clone(), if soft_of(j) { alpha(bar_inks[j], 0.28) } else { c(bar_inks[j]) })).collect();
    let rtop = right.as_ref().map_or(ltop, |r| r.0);
    let lines: Vec<(Vec<Option<f64>>, f64, gpui::Hsla)> = x
        .lines
        .iter()
        .enumerate()
        .map(|(j, l)| (l.values.clone(), if l.right { rtop } else { ltop }, c(LINE_INKS[j % LINE_INKS.len()])))
        .collect();
    let plot = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            grid_lines(bounds, &fracs, window);
            paint_columns(bounds, &columns, ltop, partial, window);
            for (vals, top, ink) in &lines {
                paint_line(bounds, vals, *top, partial, *ink, false, window);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();

    // 指を乗せる所（区切りごと）: 棒の内訳と線の値
    let labels: Vec<String> = x.keys.iter().map(|k| k.text(x.bucket)).collect();
    let u_ = if x.bar_ratio { "" } else { unit(p).trim() };
    let id = SharedString::from(format!("combo-{}", p.id));
    let hover = div().absolute().top_0().left_0().size_full().flex().children((0..n).map(|i| {
        let mut t = labels[i].clone();
        if x.parts.is_empty() {
            t.push_str(&format!("\n■ {}　{}{u_}", p.measure.label(), value_text(x.bars[0][i], x.bar_ratio)));
        } else {
            let sum: f64 = x.bars.iter().map(|v| v[i].unwrap_or(0.0)).sum();
            t.push_str(&format!("\n■ {} 計　{}{u_}", p.measure.label(), value_text(Some(sum), x.bar_ratio)));
            for (j, k) in x.parts.iter().enumerate().rev().filter(|(j, _)| x.bars[*j][i].is_some()) {
                t.push_str(&format!("\n　{}　{}{u_}", k.text(None), value_text(x.bars[j][i], x.bar_ratio)));
            }
        }
        for l in &x.lines {
            let side = if l.right { "（右）" } else { "" };
            t.push_str(&format!("\n━ {}{side}　{}", l.name, value_text(l.values[i], l.ratio)));
        }
        if let (true, Some(th)) = (i + 1 == n, x.through) {
            t.push_str(&format!("\n{} までのデータ（この区切りはまだ途中）", gb_core::time::short(th, th)));
        }
        div().id((id.clone(), i)).flex_1().h_full().hover(|s| s.bg(alpha(pal::ACC, 0.06))).tooltip(tip(t))
    }));

    // 右で読む線が 1 本なら、右の目盛りの字をその線の色に（どの線の目盛りかを色で結ぶ）
    let right_lines: Vec<usize> = x.lines.iter().enumerate().filter(|(_, l)| l.right).map(|(j, _)| j).collect();
    let right_ink = match right_lines.as_slice() {
        [j] => LINE_INKS[j % LINE_INKS.len()],
        _ => pal::FAINT,
    };
    let right_ratio = x.lines.iter().filter(|l| l.right).all(|l| l.ratio);
    let body = div()
        .flex()
        .flex_1()
        .min_h_0()
        .pt(u(8.))
        .child(axis(&(ltop, ltick), x.bar_ratio, true, pal::FAINT, plot_h))
        .child(div().relative().flex_1().h_full().child(plot).child(hover))
        .children(right.as_ref().map(|r| axis(r, right_ratio, false, right_ink, plot_h)));
    let x_axis = charts::x_axis(&labels, x.bucket.is_none()).when(right.is_some(), |d| d.pr(u(AXIS_W)));
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(key(p, x, &bar_inks, b))
        .child(div().flex().flex_col().flex_1().min_h_0().child(body).child(x_axis))
        .into_any_element()
}
