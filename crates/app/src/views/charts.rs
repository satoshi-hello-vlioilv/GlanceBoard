//! グラフ（推移の縦棒・折れ線・小さな推移）。棒と線は canvas で描き、字（目盛り・日付）は div で重ねる（字をくっきり、選べるように）。
//!
//! 決め:
//! - 目盛りは 0 から（棒の長さで比べるので、途中から始めない）。区切りは切りの良い数（1・2・2.5・5 × 10ⁿ）。
//! - 日付の字は多くて 8 つ（重ならない）。どの棒も、指を乗せれば日付と値が出る。
//! - 色は主の色 1 つ（同じ数え方の棒を色で分けない）。
//! - 最後の区切りがまだ途中（最新の日の朝まで など）なら、その棒・線は淡く描く。途中の小さな値を「落ちた」と読ませない
//!   （目は濃さの違いを先に拾う。淡い = まだ決まっていない、と言葉でも控えに添える）。

use crate::theme::{alpha, c, fs, mono_font, pal, u};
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

/// 推移の点（字・値）。
pub struct Points {
    pub labels: Vec<String>,
    pub values: Vec<f64>,
    pub ratio: bool,
    /// 指を乗せたときの値の後ろの言葉（「件」など）
    pub unit: String,
    /// 最後の区切りが途中なら、データがどこまでか（「12/18 03:53」）
    pub through: Option<String>,
}

/// 目盛り（0〜上端・区切り）。
fn ticks(values: &[f64], ratio: bool) -> (f64, Vec<f64>) {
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

const AXIS_W: f32 = 48.0;

/// 推移（縦棒 or 折れ線）。
pub fn trend(id: SharedString, p: Points, line: bool) -> AnyElement {
    let n = p.values.len();
    if n == 0 {
        return empty("この期間にはデータがありません").into_any_element();
    }
    let (top, tick) = ticks(&p.values, p.ratio);
    let vals = p.values.clone();
    let partial = p.through.is_some();
    let fracs = tick_frac(top, &tick);
    let plot = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            grid_lines(b, &fracs, window);
            if line {
                paint_line(b, &vals, top, partial, window);
            } else {
                paint_columns(b, &vals, top, partial, window);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    // 指を乗せる所（棒ごと）
    let hover = div().absolute().top_0().left_0().size_full().flex().children((0..n).map(|i| {
        let mut t = format!("{}　{}{}", p.labels[i], value_text(Some(p.values[i]), p.ratio), if p.ratio { "" } else { p.unit.as_str() });
        if let (true, Some(th)) = (i + 1 == n, &p.through) {
            t.push_str(&format!("\n{th} までのデータ（この区切りはまだ途中）"));
        }
        div().id((id.clone(), i)).flex_1().h_full().hover(|s| s.bg(alpha(pal::ACC, 0.06))).tooltip(tip(t))
    }));
    let y_axis = div().relative().w(u(AXIS_W)).h_full().flex_none().children(tick.iter().map(|&v| {
        div()
            .absolute()
            .right(u(8.))
            .top(relative((1.0 - v / top) as f32))
            .mt(u(-8.))
            .text_size(u(fs::XS))
            .text_color(c(pal::FAINT))
            .child(value_text(Some(v), p.ratio))
    }));
    // 目盛りの日付は多くて 6 つ。曜日は省く（棒に指を置くと、曜日つきの全部を出す）。右端に寄る物は右へそろえ、切らない
    let every = n.div_ceil(6).max(1);
    let x_axis = div().pl(u(AXIS_W)).h(u(18.)).child(div().relative().size_full().children((0..n).step_by(every).map(|i| {
        let text = p.labels[i].split('(').next().unwrap_or_default().to_string();
        let at = div().absolute().top_0().whitespace_nowrap().text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(text);
        if (i as f32 + 0.5) / n as f32 > 0.8 {
            at.right(relative(1.0 - (i + 1) as f32 / n as f32))
        } else {
            at.left(relative(i as f32 / n as f32))
        }
    })));
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(div().flex().flex_1().min_h_0().pt(u(8.)).child(y_axis).child(div().relative().flex_1().h_full().child(plot).child(hover)))
        .child(x_axis)
        .into_any_element()
}

fn tick_frac(top: f64, ticks: &[f64]) -> Vec<f32> {
    ticks.iter().map(|v| (v / top) as f32).collect()
}

fn at(b: Bounds<Pixels>, fx: f32, fy: f32) -> gpui::Point<Pixels> {
    point(b.origin.x + b.size.width * fx, b.origin.y + b.size.height * (1.0 - fy))
}

fn grid_lines(b: Bounds<Pixels>, fracs: &[f32], window: &mut Window) {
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

fn paint_columns(b: Bounds<Pixels>, vals: &[f64], top: f64, partial: bool, window: &mut Window) {
    let n = vals.len() as f32;
    let slot = f32::from(b.size.width) / n;
    let w = (slot * 0.68).clamp(1.0, 48.0);
    for (i, &v) in vals.iter().enumerate() {
        if v <= 0.0 {
            continue;
        }
        let h = (v / top) as f32 * f32::from(b.size.height);
        let x = b.origin.x + px(slot * i as f32 + (slot - w) / 2.0);
        let y = b.origin.y + b.size.height - px(h);
        let r = px((w / 6.0).min(3.0));
        let soft = is_partial(i, vals.len(), partial);
        let quad = gpui::fill(Bounds::new(point(x, y), gpui::size(px(w), px(h))), c(if soft { pal::DATA_SOFT } else { pal::DATA }))
            .corner_radii(gpui::Corners { top_left: r, top_right: r, bottom_left: px(0.), bottom_right: px(0.) });
        window.paint_quad(if soft { quad.border_widths(px(1.)).border_color(c(pal::DATA)) } else { quad });
    }
}

fn paint_line(b: Bounds<Pixels>, vals: &[f64], top: f64, partial: bool, window: &mut Window) {
    let n = vals.len();
    let fx = |i: usize| (i as f32 + 0.5) / n as f32;
    let fy = |v: f64| (v / top) as f32;
    if n > 1 {
        // 下を淡く塗る（線の下の量が分かる）
        let mut area = PathBuilder::fill();
        area.move_to(at(b, fx(0), 0.0));
        for (i, &v) in vals.iter().enumerate() {
            area.line_to(at(b, fx(i), fy(v)));
        }
        area.line_to(at(b, fx(n - 1), 0.0));
        area.close();
        if let Ok(p) = area.build() {
            window.paint_path(p, alpha(pal::DATA, 0.10));
        }
        // 決まった所までは濃く、途中の区切りへ向かう最後の 1 本は淡く
        let solid = if partial { n - 1 } else { n };
        stroke(&(0..solid).map(|i| at(b, fx(i), fy(vals[i]))).collect::<Vec<_>>(), px(2.), c(pal::DATA), window);
        if partial {
            stroke(&[at(b, fx(n - 2), fy(vals[n - 2])), at(b, fx(n - 1), fy(vals[n - 1]))], px(2.), alpha(pal::DATA, 0.35), window);
        }
    }
    if n <= 40 {
        for (i, &v) in vals.iter().enumerate() {
            let q = at(b, fx(i), fy(v));
            let ink = if is_partial(i, n, partial) { alpha(pal::DATA, 0.45) } else { c(pal::DATA) };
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
    div().font_family(mono_font()).child(text)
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
}
