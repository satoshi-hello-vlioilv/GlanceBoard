//! スライサー（項目の値を並べて、押してボード全体を絞る札）。
//!
//! 決め:
//! - 値は多い順に縦 1 列、左に □（選ぶと琥珀の ✓）、右に件数と細い棒（どれが多いかを読まずに分かる）。
//! - いくつでも選べる（押すたびに足す・外す）。選んでいる間は見出しの下に「n 件を選択中 · すべて」。「すべて」で外す。
//! - このパネル自身は自分の列で絞らない（選んでいない値も消えず、続けて押せる。ボードのほかのパネルは絞られる）。

use super::charts::{self, value_text};
use super::panel::label_width;
use crate::state::state;
use crate::theme::{alpha, c, fs, mono_font, pal, u};
use crate::widgets::{btn_quiet, tip};
use gb_core::board::{Board, Panel};
use gb_core::query::Series;
use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, div, relative};

pub fn slicer(p: &Panel, s: &Series, b: &Board) -> AnyElement {
    if s.keys.is_empty() {
        return charts::empty("この期間には値がありません").into_any_element();
    }
    let column = p.group.clone().unwrap_or_default();
    let names: Vec<String> = s.keys.iter().map(|k| k.text(None)).collect();
    let picked: Vec<bool> = names.iter().map(|n| b.is_picked(&column, n)).collect();
    let n_picked = picked.iter().filter(|&&x| x).count();
    let max = s.values.iter().flatten().cloned().fold(0.0f64, f64::max).max(1e-9);
    let label_w = label_width(&names).min(200.0);
    let rows = div().id(("slicer", p.id)).flex().flex_col().flex_1().min_h_0().overflow_y_scroll().gap(u(1.)).children(
        names.iter().zip(&s.values).enumerate().map(|(i, (name, v))| {
            let on = picked[i];
            let soft = n_picked > 0 && !on;
            let frac = (v.unwrap_or(0.0) / max).clamp(0.0, 1.0) as f32;
            let (col, val) = (column.clone(), name.clone());
            div()
                .id(("slice", p.id * 1000 + i as u64))
                .flex()
                .flex_none()
                .items_center()
                .gap(u(8.))
                .h(u(24.))
                .px(u(4.))
                .rounded(u(4.))
                .cursor_pointer()
                .hover(|d| d.bg(alpha(pal::ACC, 0.06)))
                .tooltip(tip(if on { format!("「{name}」を外す") } else { format!("「{name}」を足して絞る") }))
                .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.toggle_value(&col, &val, cx)))
                .child(
                    div()
                        .size(u(14.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(u(3.))
                        .border_1()
                        .border_color(c(if on { pal::PICK } else { pal::REST }))
                        .bg(c(if on { pal::PICK } else { pal::PANE }))
                        .text_size(u(fs::XS))
                        .text_color(c(pal::PANE))
                        .when(on, |d| d.child("✓")),
                )
                .child(
                    div()
                        .w(u(label_w))
                        .max_w(relative(0.5))
                        .flex_none()
                        .text_size(u(fs::SM))
                        .text_color(c(if soft { pal::FAINT } else { pal::TXT }))
                        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(name.clone()),
                )
                .child(div().flex_1().h(u(6.)).child(div().h_full().w(relative(frac)).rounded(u(3.)).bg(if on {
                    c(pal::PICK)
                } else if soft {
                    c(pal::LINE)
                } else {
                    c(pal::DATA_SOFT)
                })))
                .child(
                    div()
                        .w(u(52.))
                        .flex_none()
                        .text_right()
                        .text_size(u(fs::XS))
                        .font_family(mono_font())
                        .text_color(c(if soft { pal::FAINT } else { pal::SUB }))
                        .child(value_text(*v, false)),
                )
        }),
    );
    let more = s.rest.map(|(n, _)| {
        div().pt(u(4.)).text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(format!("ほか {n} 種類（上の「＋ 絞る」で探せます）"))
    });
    let head = (n_picked > 0).then(|| {
        let col = column.clone();
        div()
            .flex()
            .items_center()
            .gap(u(8.))
            .pb(u(4.))
            .text_size(u(fs::XS))
            .text_color(c(pal::PICK_INK))
            .child(format!("{n_picked} 件を選択中"))
            .child(
                btn_quiet(("slicer-all", p.id), "すべて（外す）")
                    .text_color(c(pal::ACC))
                    .tooltip(tip(format!("{column} の絞り込みを外す")))
                    .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.clear_column(&col, cx))),
            )
    });
    div().flex().flex_col().size_full().children(head).child(rows).children(more).into_any_element()
}
