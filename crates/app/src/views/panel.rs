//! パネル 1 枚（見出し・中身）。中身は数えた答え（gb_core::eval::Out）を描くだけ。
//!
//! 決め:
//! - 見出しは「何を数えたか」の言葉（自分で付けた名前があればそれ）。控えに期間と絞り込みの数。
//! - 押せる物（横棒の行）は指を乗せると地が変わる（押せると分かる）。押すとボード全体がその値で絞られる。
//! - 組む・外すの操作は、指を乗せたときだけ出す（見る人の目を数から逸らさない）。

use super::charts::{self, Points, value_text};
use crate::state::state;
use crate::theme::{alpha, c, fs, mono_font, pal, u};
use crate::widgets::{btn_quiet, tip};
use gb_core::board::{Board, Panel, Period, View};
use gb_core::eval::{Kpi, Out, Rows};
use gb_core::query::Series;
use gb_core::table::Kind;
use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, SharedString, div, relative};

/// 「前の 30 日より」など（前の期間と比べた言葉）。
fn compare_words(p: &Period) -> Option<String> {
    match p {
        Period::All => None,
        Period::Last { days: 1 } => Some("前の日より".into()),
        Period::Last { days } => Some(format!("前の {days} 日より")),
        Period::Range { .. } => Some("前の同じ長さより".into()),
    }
}

fn unit(p: &Panel) -> &'static str {
    if p.measure.agg == gb_core::query::Agg::Count { " 件" } else { "" }
}

/// パネルの控えの言葉（何で数えたか）。
fn subtitle(p: &Panel, b: &Board) -> String {
    let mut parts = vec![];
    match p.view {
        View::Kpi => parts.push(b.period.label()),
        View::Bar => parts.push(format!("多い順 {} 件", p.top)),
        View::Column | View::Line => parts.push(p.bucket.map(|k| k.label().to_string()).unwrap_or_else(|| "区切りは自動".into())),
        View::Table => parts.push("新しい順".into()),
    }
    if !p.filters.is_empty() {
        parts.push(p.filters.iter().map(|f| f.label()).collect::<Vec<_>>().join("・"));
    }
    if !p.title.trim().is_empty() && p.view != View::Table {
        parts.push(p.measure.label());
    }
    parts.join(" · ")
}

/// パネル 1 枚。
pub fn panel(p: &Panel, out: Option<&Out>, b: &Board, editing: bool, stale: bool) -> AnyElement {
    let id = p.id;
    let head = div()
        .flex()
        .items_start()
        .gap(u(8.))
        .px(u(16.))
        .pt(u(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(u(fs::MD))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(pal::TXT))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(p.title()),
                )
                .child(
                    div()
                        .text_size(u(fs::XS))
                        .text_color(c(pal::FAINT))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(subtitle(p, b)),
                ),
        )
        .child(
            div()
                .flex()
                .gap(u(2.))
                .opacity(if editing { 1. } else { 0. })
                .group_hover("panel", |s| s.opacity(1.))
                .child(
                    btn_quiet(("edit", id), "✎")
                        .tooltip(tip("このパネルを組み直す（見せ方・数え方・列）"))
                        .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.set_editing(Some(id), cx))),
                )
                .child(
                    btn_quiet(("remove", id), "✕")
                        .tooltip(tip("このパネルを外す（すぐ下の知らせから元に戻せます）"))
                        .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.remove_panel(id, cx))),
                ),
        );
    let body: AnyElement = match out {
        None => charts::empty("数えています…").into_any_element(),
        Some(Out::Problem(why)) => problem(id, why).into_any_element(),
        Some(Out::Kpi(k)) => kpi(p, k, b).into_any_element(),
        Some(Out::Series { series, ratio }) => match p.view {
            View::Bar => bars(p, series, *ratio, b),
            _ => {
                let labels = series.keys.iter().map(|k| k.text(series.bucket)).collect();
                let values = series.values.iter().map(|v| v.unwrap_or(0.0)).collect();
                charts::trend(
                    SharedString::from(format!("trend-{id}")),
                    Points { labels, values, ratio: *ratio, unit: unit(p).trim().to_string() },
                    p.view == View::Line,
                )
            }
        },
        Some(Out::Rows(r)) => table(id, r).into_any_element(),
    };
    div()
        .group("panel")
        .flex()
        .flex_col()
        .size_full()
        .bg(c(pal::PANE))
        .rounded(u(10.))
        .border_1()
        .border_color(if editing { c(pal::ACC) } else { c(pal::LINE) })
        .when(editing, |d| d.shadow_sm())
        .overflow_hidden()
        .opacity(if stale { 0.7 } else { 1. })
        .child(head)
        .child(div().flex_1().min_h_0().px(u(16.)).pb(u(12.)).pt(u(6.)).child(body))
        .into_any_element()
}

fn problem(id: u64, why: &str) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(u(8.))
        .text_size(u(fs::SM))
        .text_color(c(pal::BAD))
        .child(div().text_center().child(why.to_string()))
        .child(
            crate::widgets::btn(("fix", id), "組み直す")
                .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.set_editing(Some(id), cx))),
        )
}

fn kpi(p: &Panel, k: &Kpi, b: &Board) -> impl IntoElement + use<> {
    let delta = match (k.value, k.prev, compare_words(&b.period)) {
        (Some(now), Some(prev), Some(words)) => {
            let arrow = if now > prev {
                "▲"
            } else if now < prev {
                "▼"
            } else {
                "＝"
            };
            let change = if k.ratio {
                Some(format!("{} pt", gb_core::fmt::number(((now - prev).abs() * 1000.0).round() / 10.0)))
            } else {
                gb_core::fmt::percent_change(now, prev).map(|t| t.trim_start_matches(['+', '-', '−']).to_string())
            };
            change.map(|ch| format!("{arrow} {ch}　{words}（{}）", value_text(Some(prev), k.ratio)))
        }
        (_, None, Some(words)) => Some(format!("{words}の比べはありません")),
        _ => None,
    };
    let exact = k.value.filter(|v| v.abs() >= 10_000.0 && !k.ratio).map(gb_core::fmt::number);
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(
            div()
                .id(("kpi", p.id))
                .flex()
                .items_baseline()
                .gap(u(4.))
                .text_size(u(fs::KPI))
                .font_weight(FontWeight::BOLD)
                .text_color(c(pal::TXT))
                .line_height(relative(1.1))
                .child(value_text(k.value, k.ratio))
                .child(div().text_size(u(fs::MD)).font_weight(FontWeight::NORMAL).text_color(c(pal::SUB)).child(unit(p).trim().to_string()))
                .when_some(exact, |d, e| d.tooltip(tip(format!("{e}{}", unit(p))))),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .items_end()
                .gap(u(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(u(fs::XS))
                        .text_color(c(pal::SUB))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(delta.unwrap_or_default()),
                )
                .child(div().w(u(96.)).h(u(30.)).flex_none().child(charts::spark(k.spark.clone()))),
        )
}

/// 項目ごとの横棒（押すと、その値でボードを絞る）。
fn bars(p: &Panel, s: &Series, ratio: bool, b: &Board) -> AnyElement {
    if s.keys.is_empty() {
        return charts::empty("この期間にはデータがありません").into_any_element();
    }
    let group = p.group.clone().unwrap_or_default();
    let max = s.values.iter().flatten().cloned().fold(0.0f64, f64::max).max(s.rest.and_then(|r| r.1).unwrap_or(0.0)).max(1e-9);
    let sliced = b.slices(&group);
    let row = |label: String, v: Option<f64>, picked: bool, faded: bool| {
        let frac = (v.unwrap_or(0.0) / max).clamp(0.0, 1.0) as f32;
        let bar = if picked {
            c(pal::PICK)
        } else if faded {
            c(pal::DATA_SOFT)
        } else {
            c(pal::DATA)
        };
        div()
            .flex()
            .items_center()
            .gap(u(8.))
            .h(u(22.))
            .px(u(4.))
            .rounded(u(4.))
            .child(
                div()
                    .w(relative(0.3))
                    .flex_none()
                    .text_size(u(fs::SM))
                    .text_color(if faded { c(pal::FAINT) } else { c(pal::TXT) })
                    .when(picked, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(label),
            )
            .child(div().flex_1().h(u(12.)).child(div().h_full().w(relative(frac)).min_w(u(2.)).rounded(u(3.)).bg(bar)))
            .child(
                div()
                    .w(u(64.))
                    .flex_none()
                    .text_right()
                    .text_size(u(fs::SM))
                    .font_family(mono_font())
                    .text_color(if faded { c(pal::FAINT) } else { c(pal::SUB) })
                    .child(value_text(v, ratio)),
            )
    };
    let mut list = div().flex().flex_col().gap(u(1.));
    for (i, (k, v)) in s.keys.iter().zip(&s.values).enumerate() {
        let label = k.text(None);
        let picked = b.is_picked(&group, &label);
        let (g, l) = (group.clone(), label.clone());
        let hint = if picked {
            format!("「{label}」の絞り込みを外す")
        } else {
            format!("「{label}」でボード全体を絞る（もう 1 度押すと外す）")
        };
        list = list.child(
            row(label, *v, picked, sliced && !picked)
                .id(("bar", p.id * 1000 + i as u64))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(pal::ACC, 0.06)))
                .tooltip(tip(hint))
                .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.toggle_value(&g, &l, cx))),
        );
    }
    if let Some((n, v)) = s.rest {
        list = list.child(
            row(format!("ほか {n} 件"), v, false, true)
                .id(("rest", p.id))
                .tooltip(tip("多い順に入らなかった項目の合計（本数は ✎ から変えられます）")),
        );
    }
    div().id(("bars", p.id)).size_full().overflow_y_scroll().child(list).into_any_element()
}

/// 明細（新しい順。数は右寄せの等幅）。
fn table(id: u64, r: &Rows) -> impl IntoElement + use<> {
    let numeric: Vec<bool> = r.columns.iter().map(|(_, k)| k.is_numeric()).collect();
    let cell = |text: String, num: bool, head: bool| {
        div()
            .flex_1()
            .min_w(u(72.))
            .px(u(8.))
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .when(num, |d| d.text_right().font_family(mono_font()))
            .when(head, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(c(pal::SUB)))
            .child(text)
    };
    let header = div().flex().h(u(28.)).items_center().border_b_1().border_color(c(pal::LINE)).text_size(u(fs::SM)).children(
        r.columns.iter().zip(&numeric).map(|((n, k), &num)| {
            let mark = match k {
                Kind::Time => "時 ",
                _ => "",
            };
            cell(format!("{mark}{n}"), num, true)
        }),
    );
    let rows = div().id(("rows", id)).flex_1().min_h_0().overflow_y_scroll().children(r.cells.iter().enumerate().map(|(i, row)| {
        div()
            .flex()
            .h(u(26.))
            .items_center()
            .text_size(u(fs::SM))
            .text_color(c(pal::TXT))
            .when(i % 2 == 1, |d| d.bg(c(pal::SURFACE)))
            .children(row.iter().zip(&numeric).map(|(t, &num)| cell(t.clone(), num, false)))
    }));
    let foot = if r.total > r.cells.len() {
        format!("新しい順に {} 行を表示（全部で {} 行）", r.cells.len(), gb_core::fmt::grouped(r.total as f64, 0))
    } else {
        format!("{} 行", gb_core::fmt::grouped(r.total as f64, 0))
    };
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header)
        .child(rows)
        .child(div().pt(u(6.)).text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(foot))
}

/// パネルの中身の大きさ（升 1 段の高さ）。
pub const ROW_H: f32 = 132.0;
pub const GAP: f32 = 14.0;
