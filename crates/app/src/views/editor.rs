//! パネルを組む欄（右に出る）。変えるとすぐパネルに出る（「保存」「適用」を押させない）。
//!
//! 上から「何で見せるか → 何を数えるか → 何で分けるか → 見出し → 置き場所」の順（決める順に並べ、前の答えで後ろの選べる物が絞られる）。
//! 選べない物は消さずに灰にして、訳を指を乗せたときに言う（なぜ無いのかを推測させない）。

use super::grid::ColumnDrag;
use crate::state::{Data, state};
use crate::theme::{alpha, c, fs, pal, u};
use crate::widgets::{Ico, Tone, btn, chip, heading, icon, kind_mark, labeled, seg, seg_btn, tip};
use gb_core::board::{Accum, Board, LAYERS_MAX, Layer, Panel, Side, View};
use gb_core::layout::{self, COLS, Rect};
use gb_core::profile::ColumnStat;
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

/// 項目に使える列（文字・整数・はい/いいえ。種類の少ない物を先に、番号らしい列は後ろ）。
fn category_columns(d: &Data) -> Vec<(usize, &ColumnStat)> {
    let mut v: Vec<_> = d.stats.iter().enumerate().filter(|(_, s)| matches!(s.kind, Kind::Text | Kind::Int | Kind::Bool)).collect();
    v.sort_by_key(|(_, s)| (!s.categorical, s.identifier));
    v
}

/// 項目の列の札の説明（種類の数）。
fn distinct_note(s: &ColumnStat, top: usize) -> String {
    if s.distinct <= top {
        format!("{} 種類", s.distinct)
    } else {
        format!("{} 種類（多いので、多い順の上位だけ出します）", s.distinct)
    }
}

/// 項目の列を 1 つ選ぶ札の並び。none: 「なし」の札の言葉（選ばない事もできるとき）。skip: 選べない列（もう一方で使っている）。
#[allow(clippy::too_many_arguments)]
fn pick_column(
    key: &'static str,
    cols: Vec<(usize, &ColumnStat)>,
    current: Option<&str>,
    skip: Option<&str>,
    none: Option<&'static str>,
    top: usize,
    set: impl Fn(&mut Panel, Option<String>) + Clone + 'static,
    id: u64,
) -> Div {
    let st = move |cx: &mut gpui::App, f: Box<dyn FnOnce(&mut Panel)>| state(cx).update(cx, |s, cx| s.update_panel(id, cx, f));
    let mut w = wrap();
    if let Some(label) = none {
        let set = set.clone();
        w = w.child(
            chip((key, usize::MAX), label.to_string(), if current.is_none() { Tone::Info } else { Tone::Plain })
                .cursor_pointer()
                .when(current.is_none(), |d| d.font_weight(FontWeight::SEMIBOLD))
                .when(current.is_some(), |d| d.hover(|s| s.border_color(c(pal::ACC))))
                .on_click(move |_, _, cx| {
                    let set = set.clone();
                    st(cx, Box::new(move |p: &mut Panel| set(p, None)))
                }),
        );
    }
    // 左の欄から列を引いてきても入る（選べる列だけ）
    let cols: Vec<_> = cols.into_iter().filter(|(_, s)| Some(s.name.as_str()) != skip).collect();
    let allowed: Vec<String> = cols.iter().map(|(_, s)| s.name.clone()).collect();
    let set_drop = set.clone();
    w = w
        .rounded(u(8.))
        .can_drop(move |v, _, _| v.downcast_ref::<ColumnDrag>().is_some_and(|d| allowed.iter().any(|a| a.as_str() == d.name.as_ref())))
        .drag_over::<ColumnDrag>(|st, _, _, _| st.bg(alpha(pal::ACC, 0.12)))
        .on_drop(move |d: &ColumnDrag, _, cx| {
            let (name, set) = (d.name.to_string(), set_drop.clone());
            st(cx, Box::new(move |p: &mut Panel| set(p, Some(name))))
        });
    w.children(cols.into_iter().map(|(i, s)| {
        let on = current == Some(s.name.as_str());
        let (name, set) = (s.name.clone(), set.clone());
        column_chip((key, i), &s.name, s.kind, on, Some(distinct_note(s, top))).on_click(move |_, _, cx| {
            let (name, set) = (name.clone(), set.clone());
            st(cx, Box::new(move |p: &mut Panel| set(p, Some(name))))
        })
    }))
}

/// 日時の列。
fn time_columns(d: &Data) -> Vec<(usize, &ColumnStat)> {
    d.stats.iter().enumerate().filter(|(_, s)| s.kind == Kind::Time).collect()
}

/// 終了らしい名前か（開始と終了の組を先に選んでおく）。
fn looks_like_end(name: &str) -> bool {
    let n = name.to_lowercase();
    ["終了", "終わり", "完了", "end", "finish", "to"].iter().any(|k| n.contains(k))
}

/// ガントチャートへ替えるときの、最初の列（開始・終了・行・棒の字）。使える列から選んでおく（空のパネルを見せない）。
pub fn gantt_defaults(p: &mut Panel, d: &Data, time_column: Option<&str>) {
    let times: Vec<&str> = time_columns(d).into_iter().map(|(_, s)| s.name.as_str()).collect();
    let end =
        p.end.clone().filter(|e| times.contains(&e.as_str())).or_else(|| times.iter().find(|n| looks_like_end(n)).map(|n| n.to_string()));
    let start = p
        .start
        .clone()
        .filter(|s| times.contains(&s.as_str()) && Some(s) != end.as_ref())
        .or_else(|| time_column.filter(|t| Some(*t) != end.as_deref()).map(str::to_string))
        .or_else(|| times.iter().find(|n| Some(**n) != end.as_deref()).map(|n| n.to_string()));
    let end =
        end.filter(|e| Some(e) != start.as_ref()).or_else(|| times.iter().find(|n| Some(**n) != start.as_deref()).map(|n| n.to_string()));
    let cats: Vec<&ColumnStat> = category_columns(d).into_iter().map(|(_, s)| s).filter(|s| s.categorical).collect();
    p.group = p.group.clone().filter(|g| cats.iter().any(|s| &s.name == g)).or_else(|| cats.first().map(|s| s.name.clone()));
    p.label = p.label.clone().or_else(|| d.stats.iter().find(|s| s.identifier && s.kind != Kind::Time).map(|s| s.name.clone()));
    p.split = p.split.clone().filter(|s| Some(s) != p.group.as_ref() && cats.iter().any(|c| &c.name == s));
    (p.start, p.end) = (start, end);
    p.top = p.top.max(10);
}

/// 複合グラフへ替えるときの、横と最初の線。使える列から選んでおく（空のパネルを見せない）。
/// 横: 推移（ボードの日時の列）から替えるなら時のまま、横棒から替えるならその項目。日時の列が無ければ最初の項目。
/// 線: 横が項目なら件数の累積比率（パレート図）、時なら はい/いいえの割合、無ければ最初の数の列の平均。
pub fn combo_defaults(p: &mut Panel, d: &Data, time_column: Option<&str>) {
    let cats: Vec<&ColumnStat> = category_columns(d).into_iter().map(|(_, s)| s).filter(|s| s.categorical).collect();
    if matches!(p.view, View::Column | View::Line) || (p.view != View::Bar && time_column.is_some()) {
        p.group = None;
    }
    if p.group.is_none() && time_column.is_none() {
        p.group = cats.first().map(|s| s.name.clone());
    }
    p.split = p.split.clone().filter(|s| Some(s) != p.group.as_ref() && cats.iter().any(|c| &c.name == s));
    if p.layers.is_empty() {
        p.layers.extend(next_line(p, d));
    }
}

/// 次に足す線（まだ無い物から）: 横が項目なら棒の累積比率、ほかは はい/いいえの割合 → 数の列の平均 → 件数。
fn next_line(p: &Panel, d: &Data) -> Option<Layer> {
    let mut v = vec![];
    if p.group.is_some() && p.measure.agg.additive() {
        v.push(Layer { accum: Accum::Share, ..Layer::new(p.measure.clone()) });
    }
    v.extend(d.stats.iter().filter(|s| s.kind == Kind::Bool).map(|s| Layer::new(Measure::of(Agg::Mean, &s.name))));
    v.extend(number_columns(d).into_iter().filter(|(_, s)| !s.identifier).map(|(_, s)| Layer::new(Measure::of(Agg::Mean, &s.name))));
    v.push(Layer::new(Measure::count()));
    v.into_iter().find(|l| !p.layers.iter().any(|h| h.measure == l.measure && h.accum == l.accum))
}

/// 線 1 本の組み方: 数え方・列 → 積み方 → 目盛り（左右）。
fn layer_card(d: &Data, j: usize, l: &Layer, id: u64) -> Div {
    let st = move |cx: &mut gpui::App, f: Box<dyn FnOnce(&mut Layer)>| {
        state(cx).update(cx, |s, cx| {
            s.update_panel(
                id,
                cx,
                Box::new(move |p: &mut Panel| {
                    if let Some(l) = p.layers.get_mut(j) {
                        f(l)
                    }
                }),
            )
        })
    };
    let ink = super::combo::LINE_INKS[j % super::combo::LINE_INKS.len()];
    let key = |k: &'static str| (k, j);
    let aggs = seg().flex_wrap().children(Agg::ALL.into_iter().enumerate().map(|(i, a)| {
        let fit = if a.needs_column() { first_fit(d, a) } else { None };
        let usable = !a.needs_column() || fit.is_some();
        let b = seg_btn(("lagg", j * 10 + i), a.label(), l.measure.agg == a);
        if !usable {
            return b.opacity(0.45).tooltip(tip("この数え方に使える列がありません"));
        }
        b.on_click(move |_, _, cx| {
            let fit = fit.clone();
            st(
                cx,
                Box::new(move |l: &mut Layer| {
                    let keep = l.measure.column.clone().filter(|_| a.needs_column());
                    l.measure = Measure { agg: a, column: keep.or(fit) };
                    if !a.additive() {
                        l.accum = Accum::None;
                    }
                }),
            )
        })
    }));
    let cols = l.measure.agg.needs_column().then(|| {
        wrap().children(d.stats.iter().enumerate().filter(|(_, s)| l.measure.agg.fits(s.kind)).map(|(i, s)| {
            let on = l.measure.column.as_deref() == Some(s.name.as_str());
            let name = s.name.clone();
            column_chip(("lcol", j * 1000 + i), &s.name, s.kind, on, None).on_click(move |_, _, cx| {
                let name = name.clone();
                st(cx, Box::new(move |l: &mut Layer| l.measure.column = Some(name)))
            })
        }))
    });
    let additive = l.measure.agg.additive();
    let accums = seg().children(Accum::ALL.into_iter().enumerate().map(|(i, a)| {
        let b = seg_btn(("lacc", j * 10 + i), a.label(), l.accum == a);
        match a {
            _ if a != Accum::None && !additive => b.opacity(0.45).tooltip(tip("件数・合計の線で使えます（平均などは足し上げられません）")),
            Accum::Share => b
                .tooltip(tip("左から足し上げた値の、全体に対する割合（右の目盛り 0〜100%）。項目の多い順と組むとパレート図"))
                .on_click(move |_, _, cx| st(cx, Box::new(move |l: &mut Layer| l.accum = a))),
            Accum::Running => b
                .tooltip(tip("左から足し上げた値（推移なら、その時点までの合計）"))
                .on_click(move |_, _, cx| st(cx, Box::new(move |l: &mut Layer| l.accum = a))),
            Accum::None => b.on_click(move |_, _, cx| st(cx, Box::new(move |l: &mut Layer| l.accum = a))),
        }
    }));
    let sides =
        seg().children([(Side::Auto, "自動"), (Side::Left, "左"), (Side::Right, "右")].into_iter().enumerate().map(|(i, (sd, word))| {
            seg_btn(("lside", j * 10 + i), word, l.side == sd)
                .when(sd == Side::Auto, |b| b.tooltip(tip("棒と同じ単位で、桁も近ければ左。割合や単位の違う線は右")))
                .on_click(move |_, _, cx| st(cx, Box::new(move |l: &mut Layer| l.side = sd)))
        }));
    let remove = btn(key("ldrop"), "×").tooltip(tip("この線を外す")).on_click(move |_, _, cx| {
        state(cx).update(cx, |s, cx| {
            s.update_panel(
                id,
                cx,
                Box::new(move |p: &mut Panel| {
                    if j < p.layers.len() {
                        p.layers.remove(j);
                    }
                }),
            )
        })
    });
    div()
        .flex()
        .flex_col()
        .gap(u(6.))
        .p(u(10.))
        .rounded(u(8.))
        .border_1()
        .border_color(c(pal::LINE))
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(8.))
                .child(div().w(u(18.)).h(u(3.)).rounded(u(2.)).bg(c(ink)))
                .child(
                    div()
                        .flex_1()
                        .text_size(u(fs::MD))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(l.label_with(&|c| d.stat(c).is_some_and(|s| s.kind == Kind::Bool))),
                )
                .child(remove),
        )
        .child(aggs)
        .children(cols)
        .child(div().flex().items_center().gap(u(8.)).child(heading("積み方")).child(accums))
        .child(div().flex().items_center().gap(u(8.)).child(heading("目盛り")).child(sides))
}

/// 複合グラフの組み方: 横 → 棒の積み上げ → 重ねる線（決める順。棒の数え方は上の「棒で数える物」）。
fn combo_section(p: &Panel, d: &Data, b: &Board, id: u64) -> Div {
    let st = move |cx: &mut gpui::App, f: Box<dyn FnOnce(&mut Panel)>| state(cx).update(cx, |s, cx| s.update_panel(id, cx, f));
    let note = |t: &str| div().text_size(u(fs::XS)).text_color(c(pal::SUB)).child(t.to_string());
    let time = b.time_column.clone();
    let by_time = p.group.is_none();
    let first_cat = category_columns(d).into_iter().find(|(_, s)| s.categorical).map(|(_, s)| s.name.clone());
    let kind = seg()
        .child(
            seg_btn("cx-time", format!("時の推移（{}）", time.clone().unwrap_or_else(|| "日時の列が無い".into())), by_time)
                .when(time.is_none(), |d| d.opacity(0.45))
                .when(time.is_some(), |d| d.on_click(move |_, _, cx| st(cx, Box::new(|p: &mut Panel| p.group = None)))),
        )
        .child(seg_btn("cx-item", "項目で並べる", !by_time).on_click(move |_, _, cx| {
            let first = first_cat.clone();
            st(
                cx,
                Box::new(move |p: &mut Panel| {
                    if p.group.is_none() {
                        p.group = first.filter(|f| Some(f) != p.split.as_ref());
                    }
                }),
            )
        }));
    let mut sec = section("横（何で並べるか）").child(kind);
    if by_time {
        let mut s = seg().flex_wrap().child(
            seg_btn("cbucket-auto", "自動", p.bucket.is_none()).on_click(move |_, _, cx| st(cx, Box::new(|p: &mut Panel| p.bucket = None))),
        );
        for (i, k) in Bucket::ALL.into_iter().enumerate() {
            let label = k.label().trim_end_matches("ごと").to_string();
            s = s.child(
                seg_btn(("cbucket", i), label, p.bucket == Some(k))
                    .on_click(move |_, _, cx| st(cx, Box::new(move |p: &mut Panel| p.bucket = Some(k)))),
            );
        }
        sec = sec.child(s);
    } else {
        let tops = seg().children([5usize, 10, 15, 20].into_iter().map(|n| {
            seg_btn(("ctop", n), format!("{n} 本"), p.top == n).on_click(move |_, _, cx| st(cx, Box::new(move |p: &mut Panel| p.top = n)))
        }));
        sec = sec
            .child(pick_column("cx", category_columns(d), p.group.as_deref(), p.split.as_deref(), None, p.top, |p, v| p.group = v, id))
            .child(div().flex().items_center().gap(u(8.)).child(heading("本数")).child(tops))
            .child(note("棒の合計の多い順に並べ、残りは「ほか」にまとめます"));
    }
    sec = sec.child(div().pt(u(10.)).child(heading("棒の積み上げ（値ごとに色で分けて積む）"))).child(pick_column(
        "cstack",
        category_columns(d),
        p.split.as_deref(),
        p.group.as_deref(),
        Some("なし（1 色）"),
        gb_core::eval::SPLIT_TOP,
        |p, v| p.split = v,
        id,
    ));
    let cards = p.layers.iter().enumerate().map(|(j, l)| layer_card(d, j, l, id));
    let next = next_line(p, d).filter(|_| p.layers.len() < LAYERS_MAX);
    let add = btn("cadd", "＋ 線を足す").when(next.is_none(), |bt| bt.opacity(0.45)).when_some(next, |bt, line| {
        bt.on_click(move |_, _, cx| {
            let line = line.clone();
            st(cx, Box::new(move |p: &mut Panel| p.layers.push(line)))
        })
    });
    // 棒と線の入れ替え（数える物を棒と線のどちらで見せるかを、組み直さずに替える）
    let can_swap = p.layers.first().is_some_and(|l| l.accum == Accum::None);
    let swap = btn("cswap", labeled(Ico::Swap, "棒と 1 本めの線を入れ替える", pal::SUB))
        .when(!can_swap, |b| b.opacity(0.45).tooltip(tip("累計・累積比率の線は、棒にすると意味が変わるので入れ替えません")))
        .when(can_swap, |b| {
            b.tooltip(tip("棒で数えている物を線に、1 本めの線の物を棒にする（積み上げは棒に残る）"))
                .on_click(move |_, _, cx| st(cx, Box::new(|p: &mut Panel| _ = p.swap_combo())))
        });
    sec.child(div().pt(u(10.)).child(heading(format!("重ねる線（{LAYERS_MAX} 本まで）"))))
        .children(cards)
        .when(!p.layers.is_empty(), |d| d.child(div().flex().child(swap)))
        .child(div().flex().child(add))
        .child(note("左の列を、このパネルへ引いても線を足せます。単位の違う線は右の目盛りで読みます"))
}

/// 散布図に使える数の列（番号らしい列は後ろ）。
fn number_columns(d: &Data) -> Vec<(usize, &ColumnStat)> {
    let mut v: Vec<_> = d.stats.iter().enumerate().filter(|(_, s)| s.kind.is_numeric()).collect();
    v.sort_by_key(|(_, s)| s.identifier);
    v
}

/// 数え方に合う最初の列（数の列を先に。番号らしい列は後ろ）。
fn first_fit(d: &Data, agg: Agg) -> Option<String> {
    let mut v: Vec<_> = d.stats.iter().filter(|s| agg.fits(s.kind)).collect();
    v.sort_by_key(|s| (!s.kind.is_numeric(), s.identifier));
    v.first().map(|s| s.name.clone())
}

/// ガントチャートの組み方: 開始・終了 → 行 → 目盛り → 棒の字（決める順。前の 3 つがあれば描ける）。
fn gantt_section(p: &Panel, d: &Data, id: u64) -> Div {
    let st = move |cx: &mut gpui::App, f: Box<dyn FnOnce(&mut Panel)>| state(cx).update(cx, |s, cx| s.update_panel(id, cx, f));
    let note = |t: &str| div().text_size(u(fs::XS)).text_color(c(pal::SUB)).child(t.to_string());
    let start = pick_column("gstart", time_columns(d), p.start.as_deref(), p.end.as_deref(), None, 0, |p, v| p.start = v, id);
    let end = pick_column("gend", time_columns(d), p.end.as_deref(), p.start.as_deref(), None, 0, |p, v| p.end = v, id);
    let swap = btn("g-swap", "⇄ 開始と終了を入れ替える")
        .on_click(move |_, _, cx| st(cx, Box::new(|p: &mut Panel| std::mem::swap(&mut p.start, &mut p.end))));
    let lanes = pick_column("glane", category_columns(d), p.group.as_deref(), None, Some("なし（1 行）"), p.top, |p, v| p.group = v, id);
    let tops = seg().children([10usize, 20, 30, 50].into_iter().map(|n| {
        seg_btn(("gtop", n), format!("{n} 行"), p.top == n).on_click(move |_, _, cx| st(cx, Box::new(move |p: &mut Panel| p.top = n)))
    }));
    let mut scales = seg().flex_wrap().child(
        seg_btn("gscale-auto", "自動", p.bucket.is_none())
            .tooltip(tip("見る範囲（期間）の長さに合わせて、目盛りが読みやすい単位を選ぶ"))
            .on_click(move |_, _, cx| st(cx, Box::new(|p: &mut Panel| p.bucket = None))),
    );
    for (i, k) in Bucket::ALL.into_iter().enumerate() {
        scales = scales.child(
            seg_btn(("gscale", i), k.scale_label(), p.bucket == Some(k))
                .on_click(move |_, _, cx| st(cx, Box::new(move |p: &mut Panel| p.bucket = Some(k)))),
        );
    }
    let mut labels: Vec<(usize, &ColumnStat)> = d.stats.iter().enumerate().filter(|(_, s)| s.kind != Kind::Time).collect();
    labels.sort_by_key(|(_, s)| !s.identifier);
    let label = pick_column("glabel", labels, p.label.as_deref(), None, Some("なし"), 0, |p, v| p.label = v, id);
    section("棒の開始と終了（日時の列）")
        .child(note("1 行が 1 本の棒になります。棒の長さは開始から終了まで"))
        .child(heading("開始"))
        .child(start)
        .child(div().pt(u(6.)).child(heading("終了")))
        .child(end)
        .child(div().flex().child(swap))
        .child(note("終了が空の行は、まだ続いている物として最新の時刻まで描きます（右の端が開いた棒）"))
        .child(div().pt(u(10.)).child(heading("行（棒を並べる項目）")))
        .child(lanes)
        .child(div().flex().items_center().gap(u(8.)).child(heading("行の数")).child(tops))
        .child(note("同じ行で重なる棒は、段を分けて並べます"))
        .child(div().pt(u(10.)).child(heading("目盛り")))
        .child(scales)
        .child(div().pt(u(10.)).child(heading("棒に書く字")))
        .child(label)
}

/// 組む欄。
pub fn editor(p: &Panel, d: &Data, b: &Board, title: &Entity<InputState>) -> AnyElement {
    let id = p.id;
    let st = move |cx: &mut gpui::App, f: Box<dyn FnOnce(&mut Panel)>| state(cx).update(cx, |s, cx| s.update_panel(id, cx, f));

    // 何で見せるか: 10 の見せ方を、何を見たいかの 3 つにまとめ、印と名前だけの小さな札にする（選ぶ物が多いほど迷う＝Hick の法則。
    // 説明は選んでいる物だけ下に出し、ほかは指を乗せたときに。v0.9.0 V5）
    let tile_of = |i: usize, v: View| {
        let on = p.view == v;
        let few_times = time_columns(d).len() < 2;
        let no_numbers = number_columns(d).is_empty();
        let off = (v.needs_time() && b.time_column.is_none()) || (v == View::Gantt && few_times) || (v == View::Hist && no_numbers);
        let tile = div()
            .id(("view", i))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(u(4.))
            .h(u(58.))
            .px(u(4.))
            .rounded(u(8.))
            .border_1()
            .border_color(if on { c(pal::ACC) } else { c(pal::LINE) })
            .bg(if on { c(pal::ACC_SOFT) } else { c(pal::PANE) })
            .child(icon(Ico::of_view(v), 20.).text_color(c(if on { pal::ACC } else { pal::SUB })))
            .child(
                div()
                    .text_size(u(fs::XS))
                    .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .text_color(if on { c(pal::ACC) } else { c(pal::TXT) })
                    .max_w_full()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(v.short()),
            );
        if off {
            tile.opacity(0.5).tooltip(tip(if v == View::Gantt {
                "開始と終了の日時の列が 2 つある表で使えます（この表の日時の列は 2 つより少ない）"
            } else if v == View::Hist {
                "数の列が無い表なので、分布は描けません"
            } else {
                "日時の列が無い表なので、推移は描けません"
            }))
        } else {
            // クロス集計・散布図・スライサーへ替えるときは、使う列を先に選んでおく（空のパネルを見せない）
            let cats: Vec<String> = category_columns(d).into_iter().filter(|(_, s)| s.categorical).map(|(_, s)| s.name.clone()).collect();
            let nums: Vec<String> = number_columns(d).into_iter().map(|(_, s)| s.name.clone()).collect();
            let mut gantt = p.clone();
            gantt_defaults(&mut gantt, d, b.time_column.as_deref());
            let mut combo = p.clone();
            combo_defaults(&mut combo, d, b.time_column.as_deref());
            tile.cursor_pointer().hover(|s| s.border_color(c(pal::ACC))).tooltip(tip(format!("{}: {}", v.label(), v.hint()))).on_click(
                move |_, _, cx| {
                    let (cats, nums, gantt, combo) = (cats.clone(), nums.clone(), gantt.clone(), combo.clone());
                    st(
                        cx,
                        Box::new(move |p: &mut Panel| {
                            if p.view != v {
                                if v == View::Cross {
                                    let g = p.group.clone().or_else(|| cats.first().cloned());
                                    let sp = p
                                        .split
                                        .clone()
                                        .filter(|s| Some(s) != g.as_ref())
                                        .or_else(|| cats.iter().find(|c| Some(*c) != g.as_ref()).cloned());
                                    (p.group, p.split) = (g, sp);
                                }
                                if v == View::Scatter {
                                    let y = p.measure.column.clone().filter(|c| nums.contains(c)).or_else(|| nums.first().cloned());
                                    p.x = p.x.clone().filter(|c| nums.contains(c) && Some(c) != y.as_ref());
                                    p.x = p.x.clone().or_else(|| nums.iter().find(|c| Some(*c) != y.as_ref()).cloned());
                                    p.measure = Measure { agg: Agg::Mean, column: y };
                                    p.split = p.split.clone().filter(|s| cats.contains(s));
                                }
                                if v == View::Hist {
                                    let keep = p.x.clone().or_else(|| p.measure.column.clone()).filter(|c| nums.contains(c));
                                    p.x = keep.or_else(|| nums.first().cloned());
                                    (p.measure, p.split) = (Measure::count(), None);
                                }
                                if v == View::Slicer {
                                    p.group = p.group.clone().filter(|g| cats.contains(g)).or_else(|| cats.first().cloned());
                                    p.split = None;
                                }
                                if v == View::Gantt {
                                    (p.start, p.end, p.group, p.label, p.split, p.top) =
                                        (gantt.start, gantt.end, gantt.group, gantt.label, gantt.split, gantt.top);
                                }
                                if v == View::Combo {
                                    (p.group, p.split, p.layers) = (combo.group, combo.split, combo.layers);
                                }
                                p.view = v;
                                p.size = v.default_size();
                                // 見せ方に合う大きさへ（左上はそのまま。当たった物は下へ押される）
                                let s = layout::from_legacy(0, 0, p.size.w, p.size.h);
                                p.at = p.at.map(|r| Rect { w: s.w, h: s.h, ..r });
                            }
                        }),
                    )
                },
            )
        }
    };
    let groups: [(&str, &[View]); 3] = [
        ("数と比べ", &[View::Kpi, View::Bar, View::Cross, View::Hist]),
        ("時の流れ", &[View::Column, View::Line, View::Combo, View::Gantt]),
        ("関係・一覧・絞る", &[View::Scatter, View::Table, View::Slicer]),
    ];
    let views = div()
        .flex()
        .flex_col()
        .gap(u(8.))
        .children(groups.into_iter().map(|(name, vs)| {
            div().flex().flex_col().gap(u(4.)).child(div().text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(name)).child(
                div()
                    .grid()
                    .grid_cols(4)
                    .gap(u(6.))
                    .children(vs.iter().map(|&v| tile_of(View::ALL.iter().position(|x| *x == v).unwrap_or(0), v))),
            )
        }))
        .child(div().px(u(10.)).py(u(8.)).rounded(u(8.)).bg(c(pal::SURFACE)).text_size(u(fs::SM)).text_color(c(pal::SUB)).child(format!(
            "{}: {}",
            p.view.label(),
            p.view.hint()
        )));

    // 何を数えるか
    let aggs = seg().flex_wrap().children(Agg::ALL.into_iter().enumerate().map(|(i, a)| {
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
    let mut what = section(if p.view == View::Combo { "棒で数える物（左の目盛り）" } else { "何を数えるか" }).child(aggs);
    // 散布図は行ごとの値、スライサーは件数なので、数え方は選ばせない
    let counts = !matches!(p.view, View::Scatter | View::Slicer | View::Gantt | View::Hist);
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
    let tops = |word: &'static str| {
        div().flex().items_center().gap(u(8.)).child(heading(word)).child(seg().children([5usize, 10, 15, 20].into_iter().map(|n| {
            seg_btn(("top", n), format!("{n} {}", if word == "本数" { "本" } else { "行" }), p.top == n)
                .on_click(move |_, _, cx| st(cx, Box::new(move |p: &mut Panel| p.top = n)))
        })))
    };
    // 色分け（もう 1 つの項目で色を分ける。選ばなければ 1 色）
    let colors = |skip: Option<&str>| {
        section("色分け（もう 1 つの項目で色を分ける）")
            .child(pick_column(
                "scol",
                category_columns(d),
                p.split.as_deref(),
                skip,
                Some("なし（1 色）"),
                gb_core::eval::SPLIT_TOP,
                |p, v| p.split = v,
                id,
            ))
            .child(div().text_size(u(fs::XS)).text_color(c(pal::SUB)).child(format!(
                "色は多い順に {} つまで（残りは灰の「ほか」）。色の見本を押すと、その値で絞れます",
                gb_core::eval::SPLIT_TOP
            )))
    };
    let mut colored = None;
    if p.view == View::Bar {
        let cols = pick_column("gcol", category_columns(d), p.group.as_deref(), None, None, p.top, |p, v| p.group = v, id);
        split = Some(section("何で分けるか（項目の列）").child(cols).child(tops("本数")));
        colored = Some(colors(p.group.as_deref()));
    }
    if p.view == View::Cross {
        // 行・列には日時の列も選べる（区切りでまとめる）
        let mut cols = category_columns(d);
        cols.extend(d.stats.iter().enumerate().filter(|(_, s)| s.kind == Kind::Time));
        let rows = pick_column("xrow", cols.clone(), p.group.as_deref(), p.split.as_deref(), None, p.top, |p, v| p.group = v, id);
        let heads =
            pick_column("xcol", cols, p.split.as_deref(), p.group.as_deref(), None, gb_core::eval::CROSS_COLS, |p, v| p.split = v, id);
        let swap = btn("swap", "⇅ 行と列を入れ替える")
            .on_click(move |_, _, cx| st(cx, Box::new(|p: &mut Panel| std::mem::swap(&mut p.group, &mut p.split))));
        split = Some(
            section("行（縦に並べる項目）")
                .child(rows)
                .child(tops("行の数"))
                .child(div().pt(u(8.)).child(heading("列（横に並べる項目）")))
                .child(heads)
                .child(div().flex().child(swap)),
        );
    }
    if p.view.needs_time() {
        let mut s = seg().flex_wrap().child(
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
        colored = Some(colors(None));
    }
    if p.view == View::Scatter {
        let mut xs = number_columns(d);
        xs.extend(d.stats.iter().enumerate().filter(|(_, s)| s.kind == Kind::Time));
        let pick_num = |key: &'static str, cols: Vec<(usize, &ColumnStat)>, current: Option<&str>, set: fn(&mut Panel, String)| {
            wrap().children(cols.into_iter().map(move |(i, s)| {
                let on = current == Some(s.name.as_str());
                let name = s.name.clone();
                column_chip((key, i), &s.name, s.kind, on, None).on_click(move |_, _, cx| {
                    let name = name.clone();
                    st(cx, Box::new(move |p: &mut Panel| set(p, name)))
                })
            }))
        };
        let swap = btn("xy-swap", "⇅ 横と縦を入れ替える").on_click(move |_, _, cx| {
            st(
                cx,
                Box::new(|p: &mut Panel| {
                    if p.x.as_deref().is_some_and(|x| !x.is_empty()) {
                        std::mem::swap(&mut p.x, &mut p.measure.column);
                    }
                }),
            )
        });
        split = Some(
            section("横（X）")
                .child(pick_num("sx", xs, p.x.as_deref(), |p, v| p.x = Some(v)))
                .child(div().pt(u(8.)).child(heading("縦（Y）")))
                .child(pick_num("sy", number_columns(d), p.measure.column.as_deref(), |p, v| p.measure.column = Some(v)))
                .child(div().flex().child(swap))
                .child(div().text_size(u(fs::XS)).text_color(c(pal::SUB)).child(format!(
                    "1 点が 1 行。{} 点より多いときは等しい間隔で間引き、直線と相関は全部の行で引きます",
                    gb_core::fmt::number(gb_core::query::SCATTER_MAX as f64)
                ))),
        );
        colored = Some(colors(None));
    }
    if p.view == View::Hist {
        let cols = wrap().children(number_columns(d).into_iter().map(|(i, s)| {
            let on = p.x.as_deref() == Some(s.name.as_str());
            let name = s.name.clone();
            column_chip(("hcol", i), &s.name, s.kind, on, None).on_click(move |_, _, cx| {
                let name = name.clone();
                st(cx, Box::new(move |p: &mut Panel| p.x = Some(name)))
            })
        }));
        split = Some(
            section("値の列（ばらつきを見る数の列）").child(cols).child(
                div()
                    .text_size(u(fs::XS))
                    .text_color(c(pal::SUB))
                    .child("値をきりのよい幅で区切り、区切りごとの行の数を棒にします。平均とばらつき（σ）は見出しの下に出ます"),
            ),
        );
    }
    if p.view == View::Slicer {
        let cols =
            pick_column("slcol", category_columns(d), p.group.as_deref(), None, None, gb_core::eval::SLICER_TOP, |p, v| p.group = v, id);
        split = Some(section("絞る項目").child(cols).child(
            div().text_size(u(fs::XS)).text_color(c(pal::SUB)).child("値を押すと、ボード全体がその値で絞られます（いくつでも選べます）"),
        ));
    }
    if p.view == View::Combo {
        split = Some(combo_section(p, d, b, id));
    }
    if p.view == View::Gantt {
        split = Some(gantt_section(p, d, id));
        colored = Some(colors(p.group.as_deref()));
    }
    if p.view == View::Table {
        let shown: Vec<String> = if p.columns.is_empty() {
            d.table.columns.iter().take(gb_core::eval::TABLE_COLUMNS).map(|c| c.name.clone()).collect()
        } else {
            p.columns.clone()
        };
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
                .child("動かす: パネルの見出しを引く · 大きさ: 右下の角を引く\nキーでも: 矢印で動かす · Shift+矢印で大きさ"),
        )
        .child(
            div()
                .flex()
                .gap(u(6.))
                .child(
                    btn("dup", "複製")
                        .tooltip(tip("同じパネルをすぐ下に作る（数え方を少し変えて並べて比べる）"))
                        .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.duplicate_panel(id, cx))),
                )
                .child(div().flex_1())
                .child(
                    btn("drop", "削除")
                        .text_color(c(pal::BAD))
                        .tooltip(tip("このパネルを削除する（知らせから元に戻せます）"))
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
                .child(div().flex_1().text_size(u(fs::LG)).font_weight(FontWeight::SEMIBOLD).child("パネルの設定"))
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
                .when(counts, |d| d.child(what))
                .children(split)
                .children(colored)
                .child(name)
                .child(place),
        )
        .into_any_element()
}
