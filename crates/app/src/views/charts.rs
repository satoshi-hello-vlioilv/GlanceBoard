//! グラフ（推移の縦棒・折れ線・小さな推移）。棒と線は canvas で描き、字（目盛り・日付）は div で重ねる（字をくっきり、選べるように）。
//!
//! 決め:
//! - 目盛りは 0 から（棒の長さで比べるので、途中から始めない）。区切りは切りの良い数（1・2・2.5・5 × 10ⁿ）。
//! - 日付の字は多くて 8 つ（重ならない）。どの棒も、指を乗せれば日付と値が出る。
//! - 色は主の色 1 つ（同じ数え方の棒を色で分けない）。色分けを選んだときだけ、項目ごとに色を変える
//!   （縦棒は積み上げ = 高さが全体の量のまま、線は項目ごとに 1 本。凡例はパネルが上に出す）。
//! - 最後の区切りがまだ途中（最新の日の朝まで など）なら、その棒・線は淡く描く。途中の小さな値を「落ちた」と読ませない
//!   （目は濃さの違いを先に拾う。淡い = まだ決まっていない、と言葉でも控えに添える）。

use crate::theme::{Nums, alpha, c, fs, pal, u};
use crate::widgets::tip;
use gpui::prelude::*;
use gpui::{AnyElement, Bounds, PathBuilder, Pixels, SharedString, Window, canvas, div, point, px, relative};

/// 値の字（割合は %、ほかは短く）。
pub fn value_text(v: Option<f64>, ratio: bool) -> String {
    match v {
        None => "—".into(),
        Some(x) if ratio => format!("{}%", gb_core::fmt::number((x * 1000.0).round() / 10.0)),
        Some(x) => gb_core::fmt::compact(x),
    }
}

/// 推移の 1 本（色分けなら項目ごと。無ければ 1 本だけ）。
pub struct Line {
    pub name: String,
    /// 値が無い区切りは None（線はそこで切る。縦棒は 0）
    pub values: Vec<Option<f64>>,
    pub color: u32,
    /// 絞り込みで選ばれていない項目（淡く描く）
    pub soft: bool,
}

/// 推移の点（字・値）。
pub struct Points {
    pub labels: Vec<String>,
    pub lines: Vec<Line>,
    pub ratio: bool,
    /// 指を乗せたときの値の後ろの言葉（「件」など）
    pub unit: String,
    /// 最後の区切りが途中なら、データがどこまでか（「12/18 03:53」）
    pub through: Option<String>,
    /// 描く所の高さ（px、だいたい）。縦の目盛りの字を、重ならない間隔に間引くのに使う
    pub height: f32,
}

/// 縦の目盛りの字を、何本ごとに書くか（字の高さ 16px より詰まるなら間引く。線は全部引く）。
pub(super) fn label_every(ticks: usize, plot_h: f32) -> usize {
    ((ticks as f32 * 16.0) / plot_h.max(16.0)).ceil().max(1.0) as usize
}

/// 目盛り（0〜上端・区切り）。
pub(super) fn ticks(values: &[f64], ratio: bool) -> (f64, Vec<f64>) {
    let max = values.iter().cloned().fold(0.0f64, f64::max);
    if ratio && max <= 1.0 {
        let top = if max <= 0.5 { (max * 10.0).ceil().max(1.0) / 10.0 } else { 1.0 };
        let step = top / 4.0;
        return (top, (0..=4).map(|i| i as f64 * step).collect());
    }
    let (step, top) = gb_core::fmt::nice_ticks(max);
    let n = (top / step).round() as usize;
    (top, (0..=n).map(|i| i as f64 * step).collect())
}

pub(super) const AXIS_W: f32 = 48.0;

/// 縦棒の積み上げの高さ（区切りごとの合計）。
pub(super) fn stacks(lines: &[Line], n: usize) -> Vec<f64> {
    (0..n).map(|i| lines.iter().map(|l| l.values[i].unwrap_or(0.0).max(0.0)).sum()).collect()
}

/// 推移（縦棒 or 折れ線）。線が 2 本以上なら、縦棒は積み上げ・線は項目ごと。
pub fn trend(id: SharedString, p: Points, line: bool) -> AnyElement {
    let n = p.labels.len();
    if n == 0 || p.lines.is_empty() {
        return empty("この期間にはデータがありません").into_any_element();
    }
    let heights: Vec<f64> =
        if line { p.lines.iter().flat_map(|l| l.values.iter().flatten().copied()).collect() } else { stacks(&p.lines, n) };
    let (top, tick) = ticks(&heights, p.ratio);
    let partial = p.through.is_some();
    let fracs = tick_frac(top, &tick);
    let paint: Vec<(Vec<Option<f64>>, gpui::Hsla)> =
        p.lines.iter().map(|l| (l.values.clone(), if l.soft { alpha(l.color, 0.28) } else { c(l.color) })).collect();
    let plot = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            grid_lines(b, &fracs, window);
            if line {
                let fill = paint.len() == 1;
                for (vals, ink) in &paint {
                    paint_line(b, vals, top, partial, *ink, fill, window);
                }
            } else {
                paint_columns(b, &paint, top, partial, window);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    // 指を乗せる所（棒ごと）
    let unit = if p.ratio { "" } else { p.unit.as_str() };
    let hover = div().absolute().top_0().left_0().size_full().flex().children((0..n).map(|i| {
        let mut t = match p.lines.as_slice() {
            [one] => format!("{}　{}{unit}", p.labels[i], value_text(one.values[i], p.ratio)),
            many => {
                let mut t = p.labels[i].clone();
                if !line {
                    t.push_str(&format!("　計 {}{unit}", value_text(Some(heights[i]), p.ratio)));
                }
                for l in many.iter().rev().filter(|l| l.values[i].is_some()) {
                    t.push_str(&format!("\n■ {}　{}{unit}", l.name, value_text(l.values[i], p.ratio)));
                }
                t
            }
        };
        if let (true, Some(th)) = (i + 1 == n, &p.through) {
            t.push_str(&format!("\n{th} までのデータ（この区切りはまだ途中）"));
        }
        div().id((id.clone(), i)).flex_1().h_full().hover(|s| s.bg(alpha(pal::ACC, 0.06))).tooltip(tip(t))
    }));
    // 目盛りの字が重なるほど低いなら間引く（横の目盛り 18px と上の余白を除いた高さで見る）
    let every = label_every(tick.len(), p.height - 30.0);
    let y_axis = div().relative().w(u(AXIS_W)).h_full().flex_none().children(tick.iter().step_by(every).map(|&v| {
        div()
            .absolute()
            .right(u(8.))
            .top(relative((1.0 - v / top) as f32))
            .mt(u(-8.))
            .text_size(u(fs::XS))
            .text_color(c(pal::FAINT))
            .child(value_text(Some(v), p.ratio))
    }));
    let x_axis = x_axis(&p.labels, false);
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(div().flex().flex_1().min_h_0().pt(u(8.)).child(y_axis).child(div().relative().flex_1().h_full().child(plot).child(hover)))
        .child(x_axis)
        .into_any_element()
}

/// 横の目盛りの字。every_one: 項目なら全部（幅で切る）、時なら多くて 6 つ。曜日は省く（指を乗せれば全部を出す）。
/// 右端に寄る物は右へそろえ、切らない。
pub(super) fn x_axis(labels: &[String], every_one: bool) -> gpui::Div {
    let n = labels.len().max(1);
    let row = div().pl(u(AXIS_W)).h(u(18.));
    if every_one {
        return row.flex().children(labels.iter().map(|l| {
            div()
                .flex_1()
                .min_w_0()
                .px(u(1.))
                .flex()
                .justify_center()
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(u(fs::XS))
                .text_color(c(pal::FAINT))
                .child(l.clone())
        }));
    }
    let every = n.div_ceil(6).max(1);
    row.child(div().relative().size_full().children((0..labels.len()).step_by(every).map(|i| {
        let text = labels[i].split('(').next().unwrap_or_default().to_string();
        let at = div().absolute().top_0().whitespace_nowrap().text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(text);
        if (i as f32 + 0.5) / n as f32 > 0.8 {
            at.right(relative(1.0 - (i + 1) as f32 / n as f32))
        } else {
            at.left(relative(i as f32 / n as f32))
        }
    })))
}

/// 右の目盛り: 左と同じ高さに線が並ぶよう、左の区切りの数 n に合わせて切りの良い間隔を選ぶ（線を 2 組引かない）。
/// 区切りの数が決まっているので、間隔は細かめの候補から選ぶ（上が空きすぎて線が低く潰れないように）。
pub(super) fn aligned_ticks(max: f64, ratio: bool, n: usize) -> (f64, Vec<f64>) {
    let n = n.max(1);
    let need = (max.max(0.0) / n as f64).max(f64::MIN_POSITIVE);
    let step = if ratio && max <= 1.0 {
        [0.025, 0.05, 0.1, 0.2, 0.25, 0.5].into_iter().find(|s| *s >= need - 1e-12).unwrap_or(0.5)
    } else {
        let e = 10f64.powf(need.log10().floor());
        [1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0].into_iter().map(|m| m * e).find(|s| *s >= need - 1e-12).unwrap_or(10.0 * e)
    };
    let top = step * n as f64;
    (top, (0..=n).map(|i| i as f64 * step).collect())
}

pub(super) fn tick_frac(top: f64, ticks: &[f64]) -> Vec<f32> {
    ticks.iter().map(|v| (v / top) as f32).collect()
}

fn at(b: Bounds<Pixels>, fx: f32, fy: f32) -> gpui::Point<Pixels> {
    point(b.origin.x + b.size.width * fx, b.origin.y + b.size.height * (1.0 - fy))
}

pub(super) fn grid_lines(b: Bounds<Pixels>, fracs: &[f32], window: &mut Window) {
    for &f in fracs {
        let y = at(b, 0.0, f).y;
        let col = if f == 0.0 { c(pal::LINE) } else { c(pal::LINE2) };
        window.paint_quad(gpui::fill(Bounds::new(point(b.origin.x, y), gpui::size(b.size.width, px(1.))), col));
    }
}

/// 途中の区切り（最後）か。
fn is_partial(i: usize, n: usize, partial: bool) -> bool {
    partial && i + 1 == n
}

/// 縦棒（積み上げ。下から線の順に重ねる。角は一番上だけ丸める）。途中の区切りは淡く・縁取り。
pub(super) fn paint_columns(b: Bounds<Pixels>, lines: &[(Vec<Option<f64>>, gpui::Hsla)], top: f64, partial: bool, window: &mut Window) {
    let n = lines.first().map_or(0, |l| l.0.len());
    let slot = f32::from(b.size.width) / n as f32;
    // 棒は区切りの 6 割の幅で、頭を丸める（間が広いほど 1 本ずつ読め、軽く見える）
    let w = (slot * 0.6).clamp(1.0, 44.0);
    let r = px((w * 0.3).min(5.0));
    let scale = f32::from(b.size.height) / top as f32;
    for i in 0..n {
        let soft = is_partial(i, n, partial);
        let x = b.origin.x + px(slot * i as f32 + (slot - w) / 2.0);
        let last = lines.iter().rposition(|(v, _)| v[i].is_some_and(|x| x > 0.0));
        let mut base = 0.0f32;
        for (k, (vals, ink)) in lines.iter().enumerate() {
            let v = vals[i].unwrap_or(0.0);
            if v <= 0.0 {
                continue;
            }
            let h = v as f32 * scale;
            let y = b.origin.y + b.size.height - px(base + h);
            base += h;
            let round = if Some(k) == last { r } else { px(0.) };
            let fill = if soft { gpui::Hsla { a: ink.a * 0.3, ..*ink } } else { *ink };
            let quad = gpui::fill(Bounds::new(point(x, y), gpui::size(px(w), px(h))), fill).corner_radii(gpui::Corners {
                top_left: round,
                top_right: round,
                bottom_left: px(0.),
                bottom_right: px(0.),
            });
            window.paint_quad(if soft { quad.border_widths(px(1.)).border_color(*ink) } else { quad });
            // 積み上げの境に白い細線（隣の色と溶けない）
            if lines.len() > 1 && h > 2.0 {
                window.paint_quad(gpui::fill(Bounds::new(point(x, y), gpui::size(px(w), px(1.))), c(pal::PANE)));
            }
        }
    }
}

/// 折れ線 1 本（値の無い区切りで切る）。fill: 下を淡く塗る（1 本だけのとき。何本も塗ると重なって読めない）。
pub(super) fn paint_line(
    b: Bounds<Pixels>,
    vals: &[Option<f64>],
    top: f64,
    partial: bool,
    ink: gpui::Hsla,
    fill: bool,
    window: &mut Window,
) {
    let n = vals.len();
    let fx = |i: usize| (i as f32 + 0.5) / n as f32;
    let fy = |v: f64| (v / top) as f32;
    let faint = gpui::Hsla { a: ink.a * 0.35, ..ink };
    // 値のある区切りが続く所ごとに描く
    let mut runs: Vec<Vec<usize>> = vec![];
    for (i, v) in vals.iter().enumerate() {
        match (v, runs.last_mut()) {
            (Some(_), Some(r)) if r.last() == Some(&(i.wrapping_sub(1))) => r.push(i),
            (Some(_), _) => runs.push(vec![i]),
            _ => {}
        }
    }
    let y = |i: usize| vals[i].unwrap_or(0.0);
    for run in runs.iter().filter(|r| r.len() > 1) {
        if fill {
            let mut area = PathBuilder::fill();
            area.move_to(at(b, fx(run[0]), 0.0));
            for &i in run {
                area.line_to(at(b, fx(i), fy(y(i))));
            }
            area.line_to(at(b, fx(*run.last().unwrap()), 0.0));
            area.close();
            if let Ok(p) = area.build() {
                // 上ほど濃く、下へ消えていく塗り（線の下の量が分かり、面が重く見えない）
                let top = gpui::Hsla { a: ink.a * 0.22, ..ink };
                let bottom = gpui::Hsla { a: 0.0, ..ink };
                window.paint_path(p, gpui::linear_gradient(180., gpui::linear_color_stop(top, 0.), gpui::linear_color_stop(bottom, 1.)));
            }
        }
        // 決まった所までは濃く、途中の区切りへ向かう最後の 1 本は淡く
        let cut = if partial && run.last() == Some(&(n - 1)) { run.len() - 1 } else { run.len() };
        stroke(&run[..cut].iter().map(|&i| at(b, fx(i), fy(y(i)))).collect::<Vec<_>>(), px(2.25), ink, window);
        if cut < run.len() {
            stroke(&[at(b, fx(n - 2), fy(y(n - 2))), at(b, fx(n - 1), fy(y(n - 1)))], px(2.), faint, window);
        }
    }
    // 点の印は最後の値だけ（全部に付けると線より目立つ。どの点の値も、指を乗せれば出る）
    {
        for (i, v) in vals.iter().enumerate().skip(n.saturating_sub(1)) {
            let Some(v) = *v else { continue };
            let q = at(b, fx(i), fy(v));
            let ink = if is_partial(i, n, partial) { faint } else { ink };
            window.paint_quad(
                gpui::fill(Bounds::new(point(q.x - px(3.), q.y - px(3.)), gpui::size(px(6.), px(6.))), c(pal::PANE))
                    .corner_radii(px(3.))
                    .border_widths(px(2.))
                    .border_color(ink),
            );
        }
    }
}

/// 点をつなぐ線。
fn stroke(pts: &[gpui::Point<Pixels>], width: Pixels, color: gpui::Hsla, window: &mut Window) {
    if pts.len() < 2 {
        return;
    }
    let mut s = PathBuilder::stroke(width);
    s.move_to(pts[0]);
    for &q in &pts[1..] {
        s.line_to(q);
    }
    if let Ok(p) = s.build() {
        window.paint_path(p, color);
    }
}

/// 小さな推移（数字の横。最後の点に印）。最後の点が途中までなら、そこへの線と印を淡く・中を白くする。
pub fn spark(values: Vec<f64>, partial: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let n = values.len();
            if n < 2 {
                return;
            }
            let (lo, hi) = values.iter().fold((f64::MAX, f64::MIN), |(a, z), &v| (a.min(v), z.max(v)));
            let span = if hi > lo { hi - lo } else { 1.0 };
            let pt = |i: usize, v: f64| at(b, i as f32 / (n - 1) as f32, 0.1 + 0.8 * ((v - lo) / span) as f32);
            let partial = partial && n > 2;
            let solid = if partial { n - 1 } else { n };
            stroke(&(0..solid).map(|i| pt(i, values[i])).collect::<Vec<_>>(), px(1.5), alpha(pal::DATA, 0.85), window);
            if partial {
                stroke(&[pt(n - 2, values[n - 2]), pt(n - 1, values[n - 1])], px(1.5), alpha(pal::DATA, 0.3), window);
            }
            let q = pt(n - 1, values[n - 1]);
            let dot = gpui::fill(
                Bounds::new(point(q.x - px(3.), q.y - px(3.)), gpui::size(px(6.), px(6.))),
                c(if partial { pal::PANE } else { pal::DATA }),
            )
            .corner_radii(px(3.));
            window.paint_quad(if partial { dot.border_widths(px(1.5)).border_color(alpha(pal::DATA, 0.5)) } else { dot });
        },
    )
    .size_full()
}

/// 描く物が無いときの字。
pub fn empty(text: &str) -> gpui::Div {
    div().flex().size_full().items_center().justify_center().text_size(u(fs::SM)).text_color(c(pal::FAINT)).child(text.to_string())
}

/// 等幅の数の字（表）。
pub fn mono(text: String) -> gpui::Div {
    div().nums().child(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_start_at_zero_and_cover_the_top() {
        let (top, t) = ticks(&[3.0, 17.0, 9.0], false);
        assert_eq!(t[0], 0.0);
        assert!(top >= 17.0 && *t.last().unwrap() == top);
        let (top, t) = ticks(&[0.91, 0.97], true);
        assert_eq!((top, t.len()), (1.0, 5));
        let (top, _) = ticks(&[0.02, 0.08], true);
        assert!((top - 0.1).abs() < 1e-9, "低い割合は上端も低く");
        assert_eq!(value_text(Some(0.9543), true), "95.4%");
    }

    /// 右の目盛りは、左と同じ数の区切りで、上端が値を覆う（線の高さを読み違えない）。
    #[test]
    fn right_ticks_line_up_with_the_left_ones() {
        let (top, t) = aligned_ticks(1.0, true, 4);
        assert_eq!((top, t.len()), (1.0, 5), "累積比率は 0〜100% を 25% ずつ");
        let (top, t) = aligned_ticks(0.93, true, 5);
        assert!((top - 1.0).abs() < 1e-9 && t.len() == 6);
        let (top, t) = aligned_ticks(487.0, false, 4);
        assert_eq!((top, t.len()), (600.0, 5), "487 を 4 区切りなら 150 ずつ（上の空きは 2 割ほど）");
        let (top, _) = aligned_ticks(0.0, false, 4);
        assert!(top > 0.0);
    }
}
