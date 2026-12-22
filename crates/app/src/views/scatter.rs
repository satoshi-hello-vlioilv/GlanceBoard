//! 散布図（gb_core::query::Scatter）を描く。
//!
//! 決め:
//! - 目盛りはデータの範囲に合わせる（棒と違い、長さで比べないので 0 から始めない。点が片隅に固まらない）。
//! - 点は小さく半ば透かす（重なった所ほど濃くなり、多い所が形で分かる）。4,000 点を超える行は等しい間隔で間引き、そう書く。
//! - 引いた直線と相関は全部の行で数え、言葉で言う（「右上がり · 相関 0.62（中くらい）」。r の数だけでは読み方を思い出させる）。
//! - 色分けは横棒・推移と同じ凡例（上に 1 行。押して絞る）。絞った値の点は濃く、ほかは淡く残す（全体の形を見失わない）。

use super::charts::{self, value_text};
use super::cross::{faded, inks, legend};
use crate::theme::{alpha, c, fs, pal, u};
use crate::widgets::tip;
use gb_core::board::{Board, Panel};
use gb_core::query::{Fit, Scatter};
use gb_core::time::Bucket;
use gpui::prelude::*;
use gpui::{AnyElement, Bounds, PathBuilder, Pixels, Window, canvas, div, point, px, relative};

/// 範囲に合う目盛り（切りの良い数。下端・上端・区切り）。幅が無ければ前後に広げる。
fn span_ticks((lo, hi): (f64, f64)) -> (f64, f64, Vec<f64>) {
    let (lo, hi) = if hi > lo {
        (lo, hi)
    } else {
        let pad = if lo == 0.0 { 1.0 } else { lo.abs() * 0.1 };
        (lo - pad, hi + pad)
    };
    let (step, _) = gb_core::fmt::nice_ticks(hi - lo);
    let (a, z) = ((lo / step).floor() * step, (hi / step).ceil() * step);
    let n = ((z - a) / step).round() as usize;
    (a, z, (0..=n).map(|i| a + i as f64 * step).collect())
}

/// 相関の言葉（向きと強さ）。
pub fn fit_words(f: &Fit) -> String {
    let strength = match f.r.abs() {
        r if r < 0.2 => return format!("はっきりした関係は無い（相関 {:.2}）", f.r),
        r if r < 0.4 => "弱い",
        r if r < 0.7 => "中くらい",
        _ => "強い",
    };
    let way = if f.r > 0.0 { "右上がり" } else { "右下がり" };
    format!("{way} · 相関 {:.2}（{strength}）", f.r)
}

/// 目盛りの字（横が日時なら日付）。
fn tick_text(v: f64, time: bool) -> String {
    if time {
        let d = Bucket::Day.floor(v as i64);
        Bucket::Day.label_of(d).split('(').next().unwrap_or_default().to_string()
    } else {
        value_text(Some(v), false)
    }
}

const AXIS_W: f32 = 48.0;

/// 散布図。
/// body_h: 中身の高さ（px）。縦の目盛りの字を、重ならない間隔（18px 以上）に間引くのに使う。
pub fn scatter(p: &Panel, s: &Scatter, order: &[(String, usize)], b: &Board, body_h: f32) -> AnyElement {
    if s.points == 0 {
        return charts::empty("この期間には、両方の値がある行がありません").into_any_element();
    }
    let (x0, x1, xt) = span_ticks(s.x_span);
    let (y0, y1, yt) = span_ticks(s.y_span);
    // 枠の内側に少し余白を取る（端の値〈0 など〉の点が軸の線の外へはみ出さず、x と y の「0」がぶつからない）
    const INSET: f64 = 0.03;
    let fit = move |v: f64, a: f64, z: f64| (INSET + (1.0 - 2.0 * INSET) * (v - a) / (z - a)) as f32;
    let (fx, fy) = (move |v: f64| fit(v, x0, x1), move |v: f64| fit(v, y0, y1));
    let split = p.split.clone().unwrap_or_default();
    // 点の色（絞り込みの外の色は淡く）
    let colours = inks(&s.keys, order);
    // 点が多いほど淡くする（重なった所が濃く見え、どこに集まっているかが読める。v0.11.0 の評価: 点が塗りつぶしになる）
    let solid = match s.x.len() {
        0..=300 => 0.6,
        301..=1500 => 0.36,
        _ => 0.24,
    };
    let inks: Vec<gpui::Hsla> = (0..s.keys.len().max(1))
        .map(|j| {
            let base = colours.get(j).copied().unwrap_or(pal::DATA);
            let soft = !s.keys.is_empty() && faded(b, &split, &s.keys[j]);
            alpha(base, if soft { 0.1 } else { solid })
        })
        .collect();
    let pts: Vec<(f32, f32, u8)> =
        s.x.iter().zip(&s.y).enumerate().map(|(i, (&x, &y))| (fx(x), fy(y), s.color.get(i).copied().unwrap_or(0))).collect();
    // 淡い点を先に、濃い点を後に描く（選んだ値が上に来る）
    let order: Vec<usize> = {
        let mut o: Vec<usize> = (0..pts.len()).collect();
        o.sort_by(|&a, &b| inks[pts[a].2 as usize].a.total_cmp(&inks[pts[b].2 as usize].a));
        o
    };
    let line = s.fit.map(|f| ((fx(x0), fy(f.slope * x0 + f.intercept)), (fx(x1), fy(f.slope * x1 + f.intercept))));
    let (ygrid, xgrid): (Vec<f32>, Vec<f32>) = (yt.iter().map(|&v| fy(v)).collect(), xt.iter().map(|&v| fx(v)).collect());
    let plot = canvas(
        |_, _, _| {},
        move |bd, _, window, _| {
            grid(bd, &ygrid, &xgrid, window);
            let r = 2.5f32;
            for &i in &order {
                let (x, y, k) = pts[i];
                let at = to_px(bd, x, y);
                window.paint_quad(
                    gpui::fill(Bounds::new(point(at.x - px(r), at.y - px(r)), gpui::size(px(r * 2.0), px(r * 2.0))), inks[k as usize])
                        .corner_radii(px(r)),
                );
            }
            if let Some(((ax, ay), (zx, zy))) = line {
                stroke_clipped(bd, (ax, ay), (zx, zy), window);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    // 図の高さ（凡例・言葉・横の目盛りを除く、だいたい）に入るだけの目盛りの字（端の 0 などは残す）
    let plot_h = (body_h - 64.0).max(20.0);
    let step = ((yt.len() as f32 * 18.0) / plot_h).ceil().max(1.0) as usize;
    let y_axis = div().relative().w(u(AXIS_W)).h_full().flex_none().children(yt.iter().step_by(step).map(|&v| {
        div()
            .absolute()
            .right(u(8.))
            .top(relative(1.0 - fy(v)))
            .mt(u(-8.))
            .text_size(u(fs::XS))
            .text_color(c(pal::FAINT))
            .child(value_text(Some(v), false))
    }));
    let every = xt.len().div_ceil(6).max(1);
    let x_axis = div().pl(u(AXIS_W)).h(u(18.)).child(div().relative().size_full().children(xt.iter().step_by(every).map(|&v| {
        let f = fx(v);
        let at = div().absolute().top_0().whitespace_nowrap().text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(tick_text(v, s.x_time));
        if f > 0.85 {
            at.right(relative(1.0 - f))
        } else if f < 0.1 {
            at.left(relative(f))
        } else {
            at.left(relative(f)).ml(u(-8.))
        }
    })));
    let (xn, yn) = (p.x.clone().unwrap_or_default(), p.measure.column.clone().unwrap_or_default());
    let shown = if s.x.len() < s.points {
        format!("{} 点のうち {} 点を等しい間隔で表示", gb_core::fmt::number(s.points as f64), gb_core::fmt::number(s.x.len() as f64))
    } else {
        format!("{} 点", gb_core::fmt::number(s.points as f64))
    };
    let about = s.fit.map(|f| fit_words(&f)).unwrap_or_else(|| "点が少ないか値が一定なので、直線は引いていません".into());
    let note = div()
        .flex()
        .flex_wrap()
        .gap_x(u(12.))
        .pb(u(4.))
        .text_size(u(fs::XS))
        .child(div().text_color(c(pal::TXT)).font_weight(gpui::FontWeight::MEDIUM).child(about))
        .child(div().text_color(c(pal::FAINT)).child(shown));
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(note)
        .when(!s.keys.is_empty(), |d| d.child(legend(p, &s.keys, &colours, None, b)))
        .child(div().pl(u(AXIS_W)).text_size(u(fs::XS)).text_color(c(pal::SUB)).child(format!("↑ {yn}")))
        .child(
            div()
                .id(("scatter", p.id))
                .flex()
                .flex_1()
                .min_h_0()
                .pt(u(6.))
                .child(y_axis)
                .child(div().relative().flex_1().h_full().child(plot))
                .tooltip(tip(format!("1 点が 1 行（横: {xn} · 縦: {yn}）。線は全部の行に引いた直線"))),
        )
        .child(x_axis)
        .child(div().flex().justify_end().text_size(u(fs::XS)).text_color(c(pal::SUB)).child(format!("{xn} →")))
        .into_any_element()
}

fn to_px(b: Bounds<Pixels>, fx: f32, fy: f32) -> gpui::Point<Pixels> {
    point(b.origin.x + b.size.width * fx, b.origin.y + b.size.height * (1.0 - fy))
}

/// 目盛りの線（横も縦も淡く）。
fn grid(b: Bounds<Pixels>, ys: &[f32], xs: &[f32], window: &mut Window) {
    for &f in ys {
        let y = to_px(b, 0.0, f).y;
        window.paint_quad(gpui::fill(Bounds::new(point(b.origin.x, y), gpui::size(b.size.width, px(1.))), c(pal::LINE2)));
    }
    for &f in xs {
        let x = to_px(b, f, 0.0).x;
        window.paint_quad(gpui::fill(Bounds::new(point(x, b.origin.y), gpui::size(px(1.), b.size.height)), c(pal::LINE2)));
    }
}

/// 直線（描く枠の中だけ）。
fn stroke_clipped(b: Bounds<Pixels>, (ax, ay): (f32, f32), (zx, zy): (f32, f32), window: &mut Window) {
    // 縦が枠を出る所で切る（横は目盛りの端から端）
    let clip = |t: f32| (ax + (zx - ax) * t, ay + (zy - ay) * t);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    if (zy - ay).abs() > f32::EPSILON {
        let (ta, tz) = ((0.0 - ay) / (zy - ay), (1.0 - ay) / (zy - ay));
        let (lo, hi) = (ta.min(tz), ta.max(tz));
        (t0, t1) = (t0.max(lo), t1.min(hi));
    }
    if t0 >= t1 {
        return;
    }
    let (a, z) = (clip(t0), clip(t1));
    let mut path = PathBuilder::stroke(px(1.5));
    path.move_to(to_px(b, a.0, a.1));
    path.line_to(to_px(b, z.0, z.1));
    if let Ok(p) = path.build() {
        window.paint_path(p, c(pal::TXT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_cover_the_data_and_widen_a_single_value() {
        let (a, z, t) = span_ticks((0.31, 1.96));
        assert!(a <= 0.31 && z >= 1.96 && t.len() >= 3, "{a} {z} {t:?}");
        let (a, z, _) = span_ticks((5.0, 5.0));
        assert!(a < 5.0 && z > 5.0, "1 つの値でも幅を持たせる");
    }

    #[test]
    fn fit_is_said_in_words() {
        let f = |r| Fit { slope: r, intercept: 0.0, r };
        assert!(fit_words(&f(0.8)).starts_with("右上がり"));
        assert!(fit_words(&f(-0.5)).contains("右下がり") && fit_words(&f(-0.5)).contains("中くらい"));
        assert!(fit_words(&f(0.1)).contains("はっきりした関係は無い"));
    }
}
