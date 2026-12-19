//! 「＋ 絞る」の窓。どの列でも、値を選ぶ（件数つき・探せる）か、範囲を打って絞る。
//!
//! 決め（docs/DESIGN.md 10章 P3）:
//! - ボードに無い列でも絞れる（前は、その列の横棒をボードに足してから押すしかなかった）。
//! - 値は多い順に件数を添える（どれを選べば何行残るかが先に分かる）。押すとすぐボードが絞られる（「適用」を押させない）。
//! - 件数は今の期間とほかの列の絞り込みの中で数える（ボードの行の数・スライサーと同じ数え方。v0.6.1 R3）。
//!   期間に無い値も 0 件として後ろに残す（選べなくならない）。
//! - 数・日時の列は、下限と上限を打つ（片方だけでよい）。読めない字は、その場で訳を言う。

use super::{MainView, column_note, grouped};
use crate::state::{Data, state};
use crate::theme::{alpha, c, fs, mono_font, pal, u};
use crate::widgets::{Ico, btn, btn_icon, btn_primary, btn_quiet, heading, kind_mark, tip};
use gb_core::board::Board;
use gb_core::profile::ColumnStat;
use gb_core::query::{Cond, Filter};
use gb_core::table::Kind;
use gpui::prelude::*;
use gpui::{Context, FontWeight, Pixels, Point, div, relative};
use gpui_component::input::Input;
use std::sync::Arc;

/// 値の一覧に出す数の上限（これより多い種類は、探して出す）。
const VALUES_MAX: usize = 2000;
/// 窓の幅。
pub(super) const WIDTH: f32 = 380.0;

/// 開いている「＋ 絞る」の窓。
#[derive(Default)]
pub(super) struct Picker {
    /// 選んだ列（None なら列を選ぶ所）
    pub column: Option<String>,
    /// 列の値と件数（裏で数える。数え終わるまで None）
    pub values: Option<Arc<Vec<(String, usize)>>>,
    /// 範囲が読めなかった訳
    pub error: Option<String>,
    /// 押した所（窓はそのすぐ下に出す。押した物と窓が離れないように）。キーで開いたら None
    pub at: Option<Point<Pixels>>,
}

/// 値を選ぶ列か（でなければ範囲を打つ）。
pub(super) fn by_values(s: &ColumnStat) -> bool {
    match s.kind {
        Kind::Time => false,
        Kind::Int | Kind::Float => s.categorical,
        Kind::Text | Kind::Bool => true,
    }
}

impl MainView {
    /// 窓を開く（列を決めて開けば、その列の値・範囲から）。字の欄に指を置いておく（すぐ打って探せる）。
    pub fn open_picker(&mut self, column: Option<String>, cx: &mut Context<Self>) {
        self.open_picker_at(column, None, cx);
    }

    pub(super) fn open_picker_at(&mut self, column: Option<String>, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        self.picker = Some(Picker { at, ..Picker::default() });
        self.linker = None;
        self.page_menu = None;
        self.tables_open = false;
        self.pending_clear = true;
        self.pending_focus = true;
        match column {
            Some(c) => self.pick_column(c, cx),
            None => cx.notify(),
        }
    }

    fn pick_column(&mut self, column: String, cx: &mut Context<Self>) {
        let (Some(d), Some(b)) = (state(cx).read(cx).data.clone(), state(cx).read(cx).board.clone()) else { return };
        let Some(p) = self.picker.as_mut() else { return };
        p.column = Some(column.clone());
        p.values = None;
        p.error = None;
        self.pending_clear = true;
        self.pending_focus = true;
        if d.stat(&column).is_some_and(by_values) {
            let t = d.table.clone();
            let col = column.clone();
            let task = cx.background_spawn(async move {
                let rows = gb_core::eval::rows_without(&t, &b, &col);
                gb_core::profile::values_within(&t, &col, &rows, VALUES_MAX)
            });
            cx.spawn(async move |this, cx| {
                let v = task.await;
                let _ = this.update(cx, |me, cx| {
                    if let Some(p) = me.picker.as_mut()
                        && p.column.as_deref() == Some(column.as_str())
                    {
                        p.values = Some(Arc::new(v));
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// 探す欄で Enter: 列を選ぶ所なら、合う最初の列へ。値の一覧なら、合う最初の値を入れる・外す。範囲なら絞る。
    pub(super) fn picker_enter(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.picker.as_ref() else { return };
        let Some(d) = state(cx).read(cx).data.clone() else { return };
        let q = self.find.read(cx).value().to_lowercase();
        let hit = |t: &str| q.is_empty() || t.to_lowercase().contains(&q);
        match (p.column.clone(), p.values.clone()) {
            (None, _) => {
                if let Some(s) = d.stats.iter().find(|s| hit(&s.name)) {
                    self.pick_column(s.name.clone(), cx);
                }
            }
            (Some(col), Some(values)) => {
                if let Some((v, _)) = values.iter().find(|(v, _)| hit(v)) {
                    let v = v.clone();
                    state(cx).update(cx, |s, cx| s.toggle_value(&col, &v, cx));
                }
            }
            (Some(col), None) => {
                if let Some(s) = d.stat(&col).filter(|s| !by_values(s)) {
                    let kind = s.kind;
                    self.apply_range(&col, kind, cx);
                }
            }
        }
    }

    /// 下限・上限から絞る。
    pub(super) fn apply_range(&mut self, column: &str, kind: Kind, cx: &mut Context<Self>) {
        let (lo, hi) = (self.lo.read(cx).value().to_string(), self.hi.read(cx).value().to_string());
        match Filter::range(column, kind, &lo, &hi) {
            Ok(f) => {
                state(cx).update(cx, |s, cx| s.edit(cx, |b| b.set_filter(f)));
                self.picker = None;
            }
            Err(e) => {
                if let Some(p) = self.picker.as_mut() {
                    p.error = Some(e);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn picker_view(&self, d: &Data, b: &Board, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let p = self.picker.as_ref()?;
        let q = self.find.read(cx).value().to_lowercase();
        let close = btn_icon("picker-x", Ico::Close).tooltip(tip("閉じる（Esc）")).on_click(cx.listener(|me, _, _, cx| {
            me.picker = None;
            cx.notify();
        }));
        let stat = p.column.as_deref().and_then(|n| d.stat(n));
        let title = match stat {
            Some(s) => div()
                .flex()
                .items_center()
                .gap(u(8.))
                .child(btn_quiet("picker-back", "←").tooltip(tip("列を選び直す")).on_click(cx.listener(|me, _, _, cx| {
                    if let Some(p) = me.picker.as_mut() {
                        *p = Picker { at: p.at, ..Picker::default() };
                    }
                    cx.notify();
                })))
                .child(kind_mark(s.kind))
                .child(div().text_size(u(fs::LG)).font_weight(FontWeight::SEMIBOLD).child(s.name.clone())),
            None => div().text_size(u(fs::LG)).font_weight(FontWeight::SEMIBOLD).child("どの列で絞りますか"),
        };
        let head = div().flex().items_center().gap(u(8.)).px(u(14.)).h(u(48.)).child(div().flex_1().child(title)).child(close);
        let body = match stat {
            None => self.column_list(d, b, &q, cx).into_any_element(),
            Some(s) if by_values(s) => self.value_list(s, p, b, &q, cx).into_any_element(),
            Some(s) => self.range_form(s, p, cx).into_any_element(),
        };
        let search = (stat.is_none_or(by_values)).then(|| div().px(u(14.)).pb(u(8.)).child(Input::new(&self.find).cleanable(true)));
        let card = super::popover("picker", WIDTH).child(head).children(search).child(body);
        Some(super::floating(card, p.at))
    }

    fn column_list(&self, d: &Data, b: &Board, q: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rows = d.stats.iter().enumerate().filter(|(_, s)| q.is_empty() || s.name.to_lowercase().contains(q)).map(|(i, s)| {
            let name = s.name.clone();
            let on = b.slices(&s.name);
            div()
                .id(("pick-col", i))
                .flex()
                .items_center()
                .gap(u(10.))
                .min_h(u(40.))
                .px(u(10.))
                .rounded(u(8.))
                .cursor_pointer()
                .hover(|st| st.bg(c(pal::ACC_SOFT)))
                .child(kind_mark(s.kind))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(u(fs::MD)).child(s.name.clone()))
                        .child(div().text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(column_note(s))),
                )
                .when(on, |d| d.child(div().text_size(u(fs::XS)).text_color(c(pal::PICK_INK)).child("絞っています")))
                .on_click(cx.listener(move |me, _, _, cx| me.pick_column(name.clone(), cx)))
        });
        div().id("pick-cols").flex_1().min_h_0().overflow_y_scroll().px(u(6.)).pb(u(8.)).children(rows)
    }

    fn value_list(&self, s: &ColumnStat, p: &Picker, b: &Board, q: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Some(values) = p.values.clone() else {
            return div().p(u(16.)).text_size(u(fs::SM)).text_color(c(pal::SUB)).child("値を数えています…").into_any_element();
        };
        let total: usize = values.iter().map(|(_, n)| n).sum::<usize>();
        let max = values.first().map_or(1, |v| v.1).max(1);
        let shown: Vec<(usize, &(String, usize))> =
            values.iter().enumerate().filter(|(_, (v, _))| q.is_empty() || v.to_lowercase().contains(q)).take(300).collect();
        let hidden = values.iter().filter(|(v, _)| q.is_empty() || v.to_lowercase().contains(q)).count() - shown.len();
        let picked = b
            .slicers
            .iter()
            .find(|f| f.column == s.name)
            .and_then(|f| match &f.cond {
                Cond::In { values } => Some(values.len()),
                _ => None,
            })
            .unwrap_or(0);
        let rows = shown.into_iter().map(|(i, (v, n))| {
            let on = b.is_picked(&s.name, v);
            let (col, val) = (s.name.clone(), v.clone());
            let frac = *n as f32 / max as f32;
            div()
                .id(("pick-val", i))
                .relative()
                .flex()
                .items_center()
                .gap(u(10.))
                .h(u(30.))
                .px(u(10.))
                .rounded(u(6.))
                .cursor_pointer()
                .hover(|st| st.bg(alpha(pal::PICK, 0.10)))
                .when(on, |d| d.bg(c(pal::PICK_SOFT)))
                // 今の期間に無い値は淡く（選べるが、選んでも 0 件）
                .when(*n == 0 && !on, |d| d.opacity(0.55))
                // 件数の割合を淡い棒で（多い値が目に入る）
                .child(div().absolute().left_0().top(u(26.)).h(u(2.)).w(relative(frac)).bg(c(pal::DATA_SOFT)))
                .child(
                    div()
                        .size(u(16.))
                        .flex_none()
                        .rounded(u(4.))
                        .border_1()
                        .border_color(if on { c(pal::PICK) } else { c(pal::REST) })
                        .bg(if on { c(pal::PICK) } else { c(pal::PANE) })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(u(fs::XS))
                        .text_color(c(pal::PANE))
                        .child(if on { "✓" } else { "" }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(u(fs::MD))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(v.clone()),
                )
                .child(div().flex_none().text_size(u(fs::SM)).font_family(mono_font()).text_color(c(pal::SUB)).child(format!(
                    "{} · {:.0}%",
                    grouped(*n),
                    *n as f64 * 100.0 / total.max(1) as f64
                )))
                .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.toggle_value(&col, &val, cx)))
        });
        let foot = if picked > 0 {
            format!("{picked} 個の値で絞っています。もう 1 度押すと外れます")
        } else {
            let within = if b.slicers.iter().any(|f| f.column != s.name) {
                "今の期間とほかの絞り込みで残る"
            } else {
                "今の期間の"
            };
            format!("押した値でボード全体を絞ります（いくつでも）。件数は{within} {} 件の内訳です", grouped(total))
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(div().id("pick-vals").flex_1().min_h_0().overflow_y_scroll().px(u(6.)).children(rows).when(hidden > 0, |d| {
                d.child(
                    div()
                        .px(u(10.))
                        .py(u(6.))
                        .text_size(u(fs::XS))
                        .text_color(c(pal::FAINT))
                        .child(format!("ほか {} 個（探すと出ます）", grouped(hidden))),
                )
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .px(u(14.))
                    .py(u(10.))
                    .border_t_1()
                    .border_color(c(pal::LINE))
                    .child(div().flex_1().min_w_0().text_size(u(fs::XS)).text_color(c(pal::SUB)).child(foot))
                    .child(btn_primary("picker-done", "できた").on_click(cx.listener(|me, _, _, cx| {
                        me.picker = None;
                        cx.notify();
                    }))),
            )
            .into_any_element()
    }

    fn range_form(&self, s: &ColumnStat, p: &Picker, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (name, kind) = (s.name.clone(), s.kind);
        let span = match (s.min, s.max, kind) {
            (Some(a), Some(z), Kind::Time) => format!(
                "データは {} 〜 {}",
                gb_core::time::format(a as i64).split(' ').next().unwrap_or(""),
                gb_core::time::format(z as i64).split(' ').next().unwrap_or("")
            ),
            (Some(a), Some(z), _) => format!("データは {} 〜 {}", gb_core::fmt::number(a), gb_core::fmt::number(z)),
            _ => String::new(),
        };
        let example =
            if kind == Kind::Time { "例: 2026-10-01（上限の日も含みます）" } else { "例: 1000（片方だけでも）" };
        let field = |label: &'static str, input| {
            div().flex().flex_col().gap(u(4.)).flex_1().child(heading(label)).child(Input::new(input).cleanable(true))
        };
        div()
            .flex()
            .flex_col()
            .gap(u(10.))
            .px(u(14.))
            .pb(u(14.))
            .child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child(span))
            .child(div().flex().gap(u(10.)).child(field("下限（から）", &self.lo)).child(field("上限（まで）", &self.hi)))
            .child(div().text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(example))
            .children(p.error.clone().map(|e| div().text_size(u(fs::SM)).text_color(c(pal::BAD)).child(e)))
            .child(
                div()
                    .flex()
                    .gap(u(8.))
                    .justify_end()
                    .child(btn("picker-cancel", "やめる").on_click(cx.listener(|me, _, _, cx| {
                        me.picker = None;
                        cx.notify();
                    })))
                    .child(
                        btn_primary("picker-apply", "この範囲で絞る")
                            .on_click(cx.listener(move |me, _, _, cx| me.apply_range(&name, kind, cx))),
                    ),
            )
    }
}
