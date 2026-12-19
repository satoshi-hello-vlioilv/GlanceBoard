//! 「＋ つなぐ」の窓。ほかの表（同じファイル・別のファイル）を、今の表に組み合わせる。
//!
//! 決め（docs/DESIGN.md 10章 設計方針 1）:
//! - 選ぶのは「どの表を」だけ。つなぐ列は値の重なりから当てて先に選んでおく（考えさせない）。
//! - 横につなぐ（列を足す）と縦につなぐ（行を足す）は、表の形から向く方を上に「おすすめ」と出す。
//! - 何が起きるかを押す前に言う（足す列の名前・合う割合・つないだ後の行の数）。

use super::{MainView, floating, grouped, popover};
use crate::state::{Data, state};
use crate::theme::{c, fs, pal, u};
use crate::widgets::{Ico, Tone, btn, btn_icon, btn_primary, btn_quiet, chip, heading, tip};
use gb_core::board::{Board, SourceRef};
use gb_core::combine::{self, KeyGuess, Link};
use gb_core::load::{self, TableInfo};
use gb_core::table::Table;
use gpui::prelude::*;
use gpui::{Context, FontWeight, PathPromptOptions, Pixels, Point, div};
use std::path::PathBuf;
use std::sync::Arc;

/// 窓の幅。
const WIDTH: f32 = 440.0;
/// つなぐ列の候補を見せる数。
const GUESSES: usize = 4;

/// 選んだ表を読んで調べた物。
pub(super) struct Picked {
    pub source: SourceRef,
    pub table: Arc<Table>,
    pub guesses: Vec<KeyGuess>,
    /// 縦につなぐのに向く度合い（同じ名前の列の割合）
    pub fit: f64,
    /// 先に選んでおくつなぐ列（guesses の番号。1 列で決まらなければ 2 列）
    pub suggested: Vec<usize>,
}

/// 2 列以上でつなぐときの、組で合う割合と、右で組が重ならないか（None は調べている）。
type Combo = (Vec<usize>, Option<(f64, bool)>);

/// 開いている「＋ つなぐ」の窓。
#[derive(Default)]
pub(super) struct Linker {
    pub at: Option<Point<Pixels>>,
    /// 別のファイルを選んだら、その表の一覧（None なら今のファイル）
    pub other: Option<(PathBuf, Vec<TableInfo>)>,
    /// 読んでいる・読めなかった訳
    pub busy: Option<String>,
    pub error: Option<String>,
    pub picked: Option<Picked>,
    /// 選んだつなぐ列（guesses の番号。2 つ以上なら、全部が同じ行でつなぐ）
    pub keys: Vec<usize>,
    /// 2 列以上を選んだときの、組で合う割合と、右で組が重ならないか（裏で調べる。None は調べている）
    pub combo: Option<Combo>,
}

impl MainView {
    pub fn open_linker(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        self.picker = None;
        self.page_menu = None;
        self.tables_open = false;
        self.linker = Some(Linker { at, ..Linker::default() });
        cx.notify();
    }

    fn close_linker(&mut self, cx: &mut Context<Self>) {
        self.linker = None;
        cx.notify();
    }

    /// 別のファイルを選んで、その中の表を並べる（Parquet は表が 1 つなので、すぐ読む）。
    fn choose_file(&mut self, cx: &mut Context<Self>) {
        let rx =
            cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("つなぐ".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let p = path.clone();
            let _ = this.update(cx, |me, cx| {
                if let Some(l) = me.linker.as_mut() {
                    l.busy = Some("ファイルを調べています".into());
                    l.error = None;
                }
                cx.notify();
            });
            let info = cx.background_spawn(async move { load::inspect(&p) }).await;
            let _ = this.update(cx, |me, cx| {
                let Some(l) = me.linker.as_mut() else { return };
                l.busy = None;
                match info {
                    Ok(info) if info.tables.len() == 1 => {
                        let t = info.tables[0].name.clone();
                        me.pick_table(SourceRef { path, table: t }, cx);
                    }
                    Ok(info) => l.other = Some((path, info.tables)),
                    Err(e) => l.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 表を選んだ: 読んで、つなぐ列を当てる（裏の糸）。
    pub fn pick_table(&mut self, source: SourceRef, cx: &mut Context<Self>) {
        let Some(d) = state(cx).read(cx).data.clone() else { return };
        let Some(l) = self.linker.as_mut() else { return };
        l.busy = Some(format!("{} を読んでいます", source.label()));
        l.error = None;
        l.picked = None;
        l.keys = vec![];
        l.combo = None;
        let left = d.table.clone();
        let src = source.clone();
        let task = cx.background_spawn(async move {
            let right = load::load(&src.path, &src.table)?;
            let mut guesses = combine::guess_keys(&left, &right);
            guesses.truncate(GUESSES);
            let suggested = combine::suggest_keys(&left, &right, &guesses);
            let fit = combine::append_fit(&left, &right);
            Ok::<_, String>((Arc::new(right), guesses, fit, suggested))
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                let Some(l) = me.linker.as_mut() else { return };
                l.busy = None;
                match r {
                    Ok((table, guesses, fit, suggested)) => {
                        l.keys = suggested.clone();
                        l.picked = Some(Picked { source, table, guesses, fit, suggested });
                    }
                    Err(e) => l.error = Some(e),
                }
                me.check_combo(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// つなぐ列を入れる・外す（左か右の列が同じ候補は入れ替える。最後の 1 つは外さない）。
    fn toggle_key(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(l) = self.linker.as_mut() else { return };
        let Some(p) = &l.picked else { return };
        if l.keys.contains(&i) {
            if l.keys.len() > 1 {
                l.keys.retain(|&k| k != i);
            }
        } else if let Some(g) = p.guesses.get(i) {
            l.keys.retain(|&k| p.guesses[k].left != g.left && p.guesses[k].right != g.right);
            l.keys.push(i);
            l.keys.sort_unstable();
        }
        self.check_combo(cx);
        cx.notify();
    }

    /// 2 列以上を選んでいれば、組で合う割合を裏で調べる（選び直したら、古い答えは捨てる）。
    fn check_combo(&mut self, cx: &mut Context<Self>) {
        let Some(left) = state(cx).read(cx).data.as_ref().map(|d| d.table.clone()) else { return };
        let Some(l) = self.linker.as_mut() else { return };
        let Some(p) = &l.picked else { return };
        if l.keys.len() < 2 {
            l.combo = None;
            return;
        }
        if l.combo.as_ref().is_some_and(|(k, _)| *k == l.keys) {
            return;
        }
        let keys = l.keys.clone();
        let pairs: Vec<(String, String)> = keys.iter().map(|&k| (p.guesses[k].left.clone(), p.guesses[k].right.clone())).collect();
        let right = p.table.clone();
        l.combo = Some((keys.clone(), None));
        let task = cx.background_spawn(async move {
            let refs: Vec<(&str, &str)> = pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            combine::key_fit(&left, &right, &refs)
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                if let Some(l) = me.linker.as_mut()
                    && l.keys == keys
                {
                    l.combo = Some((keys, r));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn commit_link(&mut self, link: Link, cx: &mut Context<Self>) {
        let Some(t) = self.linker.as_ref().and_then(|l| l.picked.as_ref()).map(|p| p.table.clone()) else { return };
        state(cx).update(cx, |s, cx| s.add_link(link, t, cx));
        self.close_linker(cx);
    }

    pub(super) fn linker_view(&self, d: &Data, b: &Board, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let l = self.linker.as_ref()?;
        let back = l.picked.is_some() || l.other.is_some();
        let title = match &l.picked {
            Some(p) => format!("{} をつなぐ", p.source.table),
            None => "どの表をつなぎますか".into(),
        };
        let head = div()
            .flex()
            .items_center()
            .gap(u(8.))
            .px(u(14.))
            .h(u(48.))
            .when(back, |h| {
                h.child(btn_quiet("link-back", "←").tooltip(tip("表を選び直す")).on_click(cx.listener(|me, _, _, cx| {
                    if let Some(l) = me.linker.as_mut() {
                        if l.picked.take().is_none() {
                            l.other = None;
                        }
                        l.error = None;
                    }
                    cx.notify();
                })))
            })
            .child(div().flex_1().text_size(u(fs::LG)).font_weight(FontWeight::SEMIBOLD).child(title))
            .child(btn_icon("link-x", Ico::Close).tooltip(tip("閉じる（Esc）")).on_click(cx.listener(|me, _, _, cx| me.close_linker(cx))));
        let status = l.busy.clone().map(|t| div().px(u(14.)).py(u(10.)).text_size(u(fs::SM)).text_color(c(pal::SUB)).child(t));
        let error = l.error.clone().map(|e| div().px(u(14.)).py(u(8.)).text_size(u(fs::SM)).text_color(c(pal::BAD)).child(e));
        let body = match &l.picked {
            Some(p) => self.how_to_link(d, p, l, cx).into_any_element(),
            None => self.table_list(d, b, l, cx).into_any_element(),
        };
        Some(floating(popover("linker", WIDTH).child(head).children(status).children(error).child(body), l.at))
    }

    /// 表の一覧（今のファイルのほかの表、または選んだファイルの表）と「別のファイルから」。
    fn table_list(&self, d: &Data, b: &Board, l: &Linker, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (path, tables) = match &l.other {
            Some((p, t)) => (p.clone(), t.clone()),
            None => (d.source.path.clone(), d.info.tables.clone()),
        };
        let used: Vec<SourceRef> = b.links.iter().map(|k| k.source().clone()).collect();
        let rows = tables
            .into_iter()
            .filter(|t| {
                let s = SourceRef { path: path.clone(), table: t.name.clone() };
                s != d.source && !used.contains(&s)
            })
            .enumerate()
            .map(|(i, t)| {
                let rows = t.rows.map(|r| format!("{} 行 · ", grouped(r as usize))).unwrap_or_default();
                let note = format!("{rows}{} 列", t.columns.len());
                let s = SourceRef { path: path.clone(), table: t.name.clone() };
                div()
                    .id(("link-table", i))
                    .flex()
                    .items_center()
                    .gap(u(10.))
                    .min_h(u(44.))
                    .px(u(10.))
                    .rounded(u(8.))
                    .cursor_pointer()
                    .hover(|st| st.bg(c(pal::ACC_SOFT)))
                    .child(div().text_size(u(fs::MD)).text_color(c(pal::ACC)).child("▦"))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(u(fs::MD)).child(t.name))
                            .child(div().text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(note)),
                    )
                    .on_click(cx.listener(move |me, _, _, cx| me.pick_table(s.clone(), cx)))
            })
            .collect::<Vec<_>>();
        let where_ = match &l.other {
            Some((p, _)) => p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
            None => format!("{}（今のファイル）", d.source.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()),
        };
        let empty = rows.is_empty();
        div()
            .flex()
            .flex_col()
            .px(u(6.))
            .pb(u(10.))
            .child(div().px(u(10.)).pb(u(4.)).child(heading(where_)))
            .children(rows)
            .when(empty, |e| {
                e.child(
                    div().px(u(10.)).py(u(8.)).text_size(u(fs::SM)).text_color(c(pal::FAINT)).child("このファイルに、ほかの表はありません"),
                )
            })
            .child(
                div().px(u(10.)).pt(u(10.)).child(
                    btn("link-file", "別のファイルから選ぶ…")
                        .w_full()
                        .tooltip(tip("Parquet・SQLite のファイルの表をつなぐ"))
                        .on_click(cx.listener(|me, _, _, cx| me.choose_file(cx))),
                ),
            )
    }

    /// つなぎ方（横・縦）。向く方を上に、おすすめの印をつける。
    fn how_to_link(&self, d: &Data, p: &Picked, l: &Linker, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let join_ok = !p.guesses.is_empty();
        let append_first = p.fit >= 0.8 && p.guesses.first().is_none_or(|g| g.overlap < 0.99 || p.fit >= 0.99);
        let join = self.join_card(d, p, l, !append_first && join_ok, cx).into_any_element();
        let append = append_card(d, p, append_first, cx).into_any_element();
        let (a, b) = if append_first { (append, join) } else { (join, append) };
        div().id("link-how").flex().flex_col().gap(u(10.)).px(u(14.)).pb(u(14.)).max_h(u(520.)).overflow_y_scroll().child(a).child(b)
    }

    fn join_card(&self, d: &Data, p: &Picked, l: &Linker, best: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let keys = &l.keys;
        let multi = keys.len() > 1;
        let rows = p.guesses.iter().enumerate().map(|(i, g)| {
            let on = keys.contains(&i);
            let words = if g.left == g.right { g.left.clone() } else { format!("{} ＝ {}", g.left, g.right) };
            div()
                .id(("link-key", i))
                .flex()
                .items_center()
                .gap(u(8.))
                .px(u(10.))
                .py(u(6.))
                .rounded(u(8.))
                .cursor_pointer()
                .when(on, |r| r.bg(c(pal::ACC_SOFT)))
                .hover(|st| st.bg(c(pal::ACC_SOFT)))
                .child(div().text_size(u(fs::MD)).text_color(c(if on { pal::ACC } else { pal::REST })).child(if on {
                    "☑"
                } else {
                    "☐"
                }))
                .child(div().flex().flex_col().flex_1().min_w_0().child(div().text_size(u(fs::MD)).child(words)).when(
                    !g.unique && !multi,
                    |e| {
                        e.child(
                            div()
                                .text_size(u(fs::XS))
                                .text_color(c(pal::PICK_INK))
                                .child(format!("{} の中で値が重なります（最初の行を使う）", p.source.table)),
                        )
                    },
                ))
                .child(
                    div()
                        .flex_none()
                        .text_size(u(fs::XS))
                        .text_color(c(pal::SUB))
                        .child(format!("{}% 合う", (g.overlap * 100.0).round() as i64)),
                )
                .on_click(cx.listener(move |me, _, _, cx| me.toggle_key(i, cx)))
        });
        let chosen: Vec<&KeyGuess> = keys.iter().filter_map(|&k| p.guesses.get(k)).collect();
        let pairs: Vec<(String, String)> = chosen.iter().map(|g| (g.left.clone(), g.right.clone())).collect();
        // 2 列以上: 組で合う割合と、組で 1 行に決まるか
        let combo = multi.then(|| {
            let what = combine::key_words(&pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>());
            let (text, tone) = match l.combo.as_ref().filter(|(k, _)| k == keys).and_then(|(_, r)| *r) {
                None => (format!("{what} の組で調べています…"), pal::SUB),
                Some((fit, true)) => (format!("{what} の組で {}% 合う · 1 行に決まります", (fit * 100.0).round() as i64), pal::OK),
                Some((fit, false)) => (
                    format!(
                        "{what} の組で {}% 合う · {} の中でまだ重なります（最初の行を使う）",
                        (fit * 100.0).round() as i64,
                        p.source.table
                    ),
                    pal::PICK_INK,
                ),
            };
            div().px(u(10.)).text_size(u(fs::SM)).text_color(c(tone)).child(text)
        });
        let adds: Vec<String> =
            p.table.columns.iter().filter(|c| !pairs.iter().any(|(_, r)| *r == c.name)).map(|c| c.name.clone()).collect();
        let add_words = if adds.is_empty() || pairs.is_empty() { String::new() } else { format!("足す列: {}", list(&adds)) };
        let link = (!pairs.is_empty()).then(|| Link::join(p.source.clone(), pairs));
        let suggested_two = p.suggested.len() > 1;
        card(
            "横につなぐ（列を足す）",
            format!("{} の行ごとに、同じ値の行を {} から探して列を足します。行の数は変わりません。", d.base.name, p.source.table),
            best,
        )
        .child(heading(if suggested_two {
            "つなぐ列（1 列では決まらないので、2 列を選んであります）"
        } else {
            "つなぐ列（2 つ以上選ぶと、全部が同じ行でつなぎます）"
        }))
        .children(rows)
        .children(combo)
        .when(link.is_none(), |e| {
            e.child(
                div().text_size(u(fs::SM)).text_color(c(pal::FAINT)).child("同じ値を持つ列が見つかりません（文字・整数の列でつなぎます）"),
            )
        })
        .child(div().text_size(u(fs::XS)).text_color(c(pal::SUB)).child(add_words))
        .when_some(link, |e, link| {
            let b = if best { btn_primary("link-join", "横につなぐ") } else { btn("link-join", "横につなぐ") };
            e.child(div().flex().justify_end().child(b.on_click(cx.listener(move |me, _, _, cx| me.commit_link(link.clone(), cx)))))
        })
    }
}

fn append_card(d: &Data, p: &Picked, best: bool, cx: &mut Context<MainView>) -> impl IntoElement + use<> {
    let same = p.table.columns.iter().filter(|c| d.table.index(&c.name).is_some()).count();
    let total = p.table.columns.len();
    let after = d.table.rows + p.table.rows;
    let link = Link::Append { source: p.source.clone() };
    let ok = same > 0;
    card(
        "縦につなぐ（行を足す）",
        format!("{} の行を下へ足します（月ごとのファイルなど）。どちらの行かは「{}」の列で分かります。", p.source.table, combine::ORIGIN),
        best,
    )
    .child(
        div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child(format!("同じ名前の列 {same} / {total} · つなぐと {} 行", grouped(after))),
    )
    .when(ok, |e| {
        let b = if best { btn_primary("link-append", "縦につなぐ") } else { btn("link-append", "縦につなぐ") };
        e.child(div().flex().justify_end().child(b.on_click(cx.listener(move |me, _, _, cx| me.commit_link(link.clone(), cx)))))
    })
}

/// つなぎ方の札。おすすめには印と濃い縁。
fn card(title: &'static str, words: String, best: bool) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(u(8.))
        .p(u(12.))
        .rounded(u(10.))
        .border_1()
        .border_color(c(if best { pal::ACC } else { pal::LINE }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(8.))
                .child(div().flex_1().text_size(u(fs::MD)).font_weight(FontWeight::SEMIBOLD).child(title))
                .when(best, |h| h.child(chip("link-best", "おすすめ", Tone::Ok))),
        )
        .child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child(words))
}

/// 名前を並べる（多ければ「ほか N 列」）。
fn list(names: &[String]) -> String {
    if names.len() <= 4 { names.join("、") } else { format!("{} ほか {} 列", names[..3].join("、"), names.len() - 3) }
}
