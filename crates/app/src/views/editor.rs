//! パネルを組む欄（右に出る）。変えるとすぐパネルに出る（「保存」「適用」を押させない）。
//!
//! 上から「何で見せるか → 何を数えるか → 何で分けるか → 見出し → 置き場所」の順（決める順に並べ、前の答えで後ろの選べる物が絞られる）。
//! 選べない物は消さずに灰にして、訳を指を乗せたときに言う（なぜ無いのかを推測させない）。

use crate::state::{Data, state};
use crate::theme::{c, fs, pal, u};
use crate::widgets::{Tone, btn, chip, heading, kind_mark, seg, seg_btn, tip};
use gb_core::board::{Board, Panel, View};
use gb_core::layout::{self, COLS, Rect};
use gb_core::query::{Agg, Measure};
use gb_core::table::Kind;
use gb_core::time::Bucket;
use gpui::prelude::*;
use gpui::{AnyElement, Div, Entity, FontWeight, div};
use gpui_component::input::{Input, InputState};

/// 欄の幅。
pub const WIDTH: f32 = 360.0;

fn section(title: &str) -> Div {
    div().flex().flex_col().gap(u(8.)).pb(u(16.)).child(heading(title.to_string()))
}

fn wrap() -> Div {
    div().flex().flex_wrap().gap(u(6.))
}

/// 列を選ぶ札（型の印・名前）。on: 選んでいる。
fn column_chip(key: (&'static str, usize), name: &str, kind: Kind, on: bool, note: Option<String>) -> gpui::Stateful<Div> {
    chip(
        key,
        div().flex().items_center().gap(u(6.)).child(kind_mark(kind).size(u(16.))).child(name.to_string()),
        if on { Tone::Info } else { Tone::Plain },
    )
    .cursor_pointer()
    .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
    .when(!on, |d| d.hover(|s| s.border_color(c(pal::ACC))))
    .when_some(note, |d, n| d.tooltip(tip(n)))
}

/// 数え方に合う最初の列（数の列を先に。番号らしい列は後ろ）。
fn first_fit(d: &Data, agg: Agg) -> Option<String> {
    let mut v: Vec<_> = d.stats.iter().filter(|s| agg.fits(s.kind)).collect();
    v.sort_by_key(|s| (!s.kind.is_numeric(), s.identifier));
    v.first().map(|s| s.name.clone())
}

/// 組む欄。
pub fn editor(p: &Panel, d: &Data, b: &Board, title: &Entity<InputState>) -> AnyElement {
    let id = p.id;
    let st = move |cx: &mut gpui::App, f: Box<dyn FnOnce(&mut Panel)>| state(cx).update(cx, |s, cx| s.update_panel(id, cx, f));

    // 何で見せるか
    let views = div().grid().grid_cols(2).gap(u(6.)).children(View::ALL.into_iter().enumerate().map(|(i, v)| {
        let on = p.view == v;
        let off = v.needs_time() && b.time_column.is_none();
        let tile = div()
            .id(("view", i))
            .flex()
            .flex_col()
            .gap(u(2.))
            .p(u(10.))
            .rounded(u(8.))
            .border_1()
            .border_color(if on { c(pal::ACC) } else { c(pal::LINE) })
            .bg(if on { c(pal::ACC_SOFT) } else { c(pal::PANE) })
            .child(
                div()
                    .text_size(u(fs::MD))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if on { c(pal::ACC) } else { c(pal::TXT) })
                    .child(v.label()),
            )
            .child(div().text_size(u(fs::XS)).text_color(c(pal::SUB)).child(v.hint()));
        if off {
            tile.opacity(0.5).tooltip(tip("日時の列が無い表なので、推移は描けません"))
        } else {
            tile.cursor_pointer().hover(|s| s.border_color(c(pal::ACC))).on_click(move |_, _, cx| {
                st(
                    cx,
                    Box::new(move |p: &mut Panel| {
                        if p.view != v {
                            p.view = v;
                            p.size = v.default_size();
                            // 見せ方に合う大きさへ（左上はそのまま。当たった物は下へ押される）
                            let s = layout::from_legacy(0, 0, p.size.w, p.size.h);
                            p.at = p.at.map(|r| Rect { w: s.w, h: s.h, ..r });
                        }
                    }),
                )
            })
        }
    }));

    // 何を数えるか
    let aggs = seg().children(Agg::ALL.into_iter().enumerate().map(|(i, a)| {
        let on = p.measure.agg == a;
        let fit = if a.needs_column() { first_fit(d, a) } else { None };
        let usable = !a.needs_column() || fit.is_some();
        let b = seg_btn(("agg", i), a.label(), on);
        if !usable {
            return b.opacity(0.45).tooltip(tip("この数え方に使える列がありません"));
        }
        b.on_click(move |_, _, cx| {
            let fit = fit.clone();
            st(
                cx,
                Box::new(move |p: &mut Panel| {
                    let keep = p.measure.column.clone().filter(|_| a.needs_column());
                    p.measure = Measure { agg: a, column: keep.or(fit) };
                }),
            )
        })
    }));
    let mut what = section("何を数えるか").child(aggs);
    if p.measure.agg.needs_column() {
        let cols = wrap().children(d.stats.iter().enumerate().filter(|(_, s)| p.measure.agg.fits(s.kind)).map(|(i, s)| {
            let on = p.measure.column.as_deref() == Some(s.name.as_str());
            let name = s.name.clone();
            column_chip(("mcol", i), &s.name, s.kind, on, None).on_click(move |_, _, cx| {
                let name = name.clone();
                st(cx, Box::new(move |p: &mut Panel| p.measure.column = Some(name)))
            })
        }));
        what = what.child(cols);
    }
    if p.measure.agg == Agg::Mean && p.measure.column.as_deref().and_then(|c| d.stat(c)).is_some_and(|s| s.kind == Kind::Bool) {
        what = what.child(div().text_size(u(fs::XS)).text_color(c(pal::SUB)).child("はい/いいえの列の平均は「はい」の割合（%）で出します"));
    }

    // 何で分けるか
    let mut split = None;
    if p.view == View::Bar {
        let mut v: Vec<_> = d.stats.iter().enumerate().filter(|(_, s)| matches!(s.kind, Kind::Text | Kind::Int | Kind::Bool)).collect();
        v.sort_by_key(|(_, s)| (!s.categorical, s.identifier));
        let cols = wrap().children(v.into_iter().map(|(i, s)| {
            let on = p.group.as_deref() == Some(s.name.as_str());
            let name = s.name.clone();
            let note = if s.categorical {
                format!("{} 種類", s.distinct)
            } else {
                format!("{} 種類（多いので、多い順の上位だけ出します）", s.distinct)
            };
            column_chip(("gcol", i), &s.name, s.kind, on, Some(note)).on_click(move |_, _, cx| {
                let name = name.clone();
                st(cx, Box::new(move |p: &mut Panel| p.group = Some(name)))
            })
        }));
        let tops = seg().children([5usize, 10, 15, 20].into_iter().map(|n| {
            seg_btn(("top", n), format!("{n} 本"), p.top == n).on_click(move |_, _, cx| st(cx, Box::new(move |p: &mut Panel| p.top = n)))
        }));
        split = Some(
            section("何で分けるか（項目の列）")
                .child(cols)
                .child(div().flex().items_center().gap(u(8.)).child(heading("本数")).child(tops)),
        );
    }
    if p.view.needs_time() {
        let mut s = seg().child(
            seg_btn("bucket-auto", "自動", p.bucket.is_none())
                .tooltip(tip("期間の長さに合わせて、点が読みやすい数になる区切りを選ぶ"))
                .on_click(move |_, _, cx| st(cx, Box::new(|p: &mut Panel| p.bucket = None))),
        );
        for (i, k) in Bucket::ALL.into_iter().enumerate() {
            let label = k.label().trim_end_matches("ごと").to_string();
            s = s.child(
                seg_btn(("bucket", i), label, p.bucket == Some(k))
                    .on_click(move |_, _, cx| st(cx, Box::new(move |p: &mut Panel| p.bucket = Some(k)))),
            );
        }
        split = Some(section(&format!("区切り（{}）", b.time_column.clone().unwrap_or_default())).child(s));
    }
    if p.view == View::Table {
        let shown: Vec<String> =
            if p.columns.is_empty() { d.table.columns.iter().take(8).map(|c| c.name.clone()).collect() } else { p.columns.clone() };
        let cols = wrap().children(d.stats.iter().enumerate().map(|(i, s)| {
            let on = shown.contains(&s.name);
            let (name, all) = (s.name.clone(), shown.clone());
            column_chip(("tcol", i), &s.name, s.kind, on, None).on_click(move |_, _, cx| {
                let mut next = all.clone();
                if let Some(k) = next.iter().position(|n| n == &name) {
                    next.remove(k);
                } else {
                    next.push(name.clone());
                }
                st(cx, Box::new(move |p: &mut Panel| p.columns = next))
            })
        }));
        split = Some(section("出す列（押して出す・隠す）").child(cols));
    }

    // 置き場所（動かす・大きさは升の上で直に。ここは幅をそろえる近道と、写す・外す）
    let at = p.at;
    let widths = seg().children([(6u8, "1/4"), (8, "1/3"), (12, "1/2"), (16, "2/3"), (COLS, "全幅")].into_iter().map(|(w, l)| {
        seg_btn(("w", w as usize), l, at.is_some_and(|r| r.w == w)).on_click(move |_, _, cx| {
            if let Some(r) = at {
                state(cx).update(cx, |s, cx| s.place_panel(id, Rect { w, x: r.x.min(COLS - w), ..r }, cx))
            }
        })
    }));
    // ページが 2 つ以上なら、どのページに置くか（札へ引いても移せる）
    let pages = (b.page_count() > 1).then(|| {
        div().flex().flex_wrap().items_center().gap(u(8.)).child(heading("ページ")).child(seg().flex_wrap().children(
            (0..b.page_count()).map(|i| {
                seg_btn(("on-page", i as usize), b.page_name(i), p.page == i)
                    .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.move_panel_to_page(id, i, cx)))
            }),
        ))
    });
    let place = section("置き場所と幅")
        .children(pages)
        .child(widths)
        .child(
            div()
                .text_size(u(fs::XS))
                .text_color(c(pal::SUB))
                .child("動かす: パネルの上の ⠿ を引く · 大きさ: 右下の角を引く\nキーでも: 矢印で動かす · Shift+矢印で大きさ"),
        )
        .child(
            div()
                .flex()
                .gap(u(6.))
                .child(
                    btn("dup", "写す")
                        .tooltip(tip("同じパネルをすぐ下に作る（数え方を少し変えて並べて比べる）"))
                        .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.duplicate_panel(id, cx))),
                )
                .child(div().flex_1())
                .child(
                    btn("drop", "外す")
                        .text_color(c(pal::BAD))
                        .tooltip(tip("このパネルを外す（知らせから元に戻せます）"))
                        .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.remove_panel(id, cx))),
                ),
        );

    let name = section("見出し（空なら自動: 数えた物の言葉）").child(Input::new(title).cleanable(true));

    div()
        .id("editor")
        .flex()
        .flex_col()
        .w(u(WIDTH))
        .h_full()
        .flex_none()
        .bg(c(pal::PANE))
        .border_l_1()
        .border_color(c(pal::LINE))
        .child(
            div()
                .flex()
                .items_center()
                .h(u(52.))
                .px(u(18.))
                .border_b_1()
                .border_color(c(pal::LINE))
                .child(div().flex_1().text_size(u(fs::LG)).font_weight(FontWeight::SEMIBOLD).child("パネルを組む"))
                .child(
                    crate::widgets::btn_primary("done", "できた")
                        .tooltip(tip("閉じる（Esc）。変えた物はもうボードに入っています"))
                        .on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.set_editing(None, cx))),
                ),
        )
        .child(
            div()
                .id("editor-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(u(18.))
                .pt(u(16.))
                .child(section("何で見せるか").child(views))
                .child(what)
                .children(split)
                .child(name)
                .child(place),
        )
        .into_any_element()
}
