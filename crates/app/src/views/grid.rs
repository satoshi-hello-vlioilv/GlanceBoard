//! パネルの升（24 列 × 32px の段）。引いて動かす・角を引いて大きさを変える・キーで動かす。
//!
//! 決め（docs/DESIGN.md 10章「自由な並べ」）:
//! - 引いている間は、落とす所を影（青い枠）で見せ、ほかのパネルは落とした後の所へ先に動く（結果を先に見せる）。
//! - 引いている間は数え直さない（置き場所だけが変わる。数は同じ）。落としたときに 1 度だけ覚えに書く。
//! - 升の外で離したら、何も変えない（取り消しの手間を作らない）。
//! - 左の列を引いてきたら: 空いた所の上では、できるパネルの影（名前つき）を見せ、ほかを先に寄せる。
//!   パネルの上では、そのパネルの受け口（項目・色分け・数える値・横）を、落とした後の言葉で並べる。

use super::panel::{self, PanelDrag};
use super::{MainView, PAD};
use crate::state::state;
use crate::theme::fs;
use crate::theme::{alpha, c, pal, u};
use crate::widgets::{Ico, btn, icon};
use gb_core::board::{Board, Panel};
use gb_core::eval::BoardOut;
use gb_core::layout::{self, COLS, ROW_PX, Rect};
use gb_core::slot;
use gpui::prelude::*;
use gpui::{Bounds, canvas};
use gpui::{Context, DragMoveEvent, Pixels, Point, SharedString, div, point, relative};
use std::sync::Arc;

/// 引いている最中の物。
pub(super) struct Live {
    id: u64,
    resize: bool,
    /// 指をつかんだ所（動かす: パネルの左上から。大きさ: 右下の角から）
    grab: Point<Pixels>,
    target: Rect,
}

impl Live {
    /// 大きさを変えている（動かしているのではない）。
    pub(super) fn resize(&self) -> bool {
        self.resize
    }
}

/// 左の欄から引いている列。
#[derive(Clone)]
pub(super) struct ColumnDrag {
    pub name: SharedString,
}

/// 列を引いている間の、指の下（パネルの上か、空いた所に作るパネルの置き場所か）。
#[derive(Clone, Copy, PartialEq)]
enum Over {
    Panel(u64),
    New(Rect),
}

/// 列を引いている最中。over は升の外なら無し。
pub(super) struct ColLive {
    name: SharedString,
    over: Option<Over>,
}

/// 列を落とす所（升の左上からの指の位置）。パネルの上ならそのパネル、空いた所なら指を上の真ん中にした置き場所。
fn column_target(b: &Board, size: Rect, pos: Point<Pixels>, col: f32, row: f32) -> Over {
    let (cx, cy) = ((f32::from(pos.x) / col).max(0.) as u8, (f32::from(pos.y) / row).max(0.) as u16);
    let cell = Rect { x: cx.min(COLS - 1), y: cy, w: 1, h: 1 };
    match b.panels.iter().zip(b.rects()).find(|(p, r)| p.page == b.page && r.overlaps(&cell)) {
        Some((p, _)) => Over::Panel(p.id),
        None => {
            let x = (cell.x as i32 - size.w as i32 / 2).clamp(0, (COLS - size.w) as i32) as u8;
            Over::New(Rect { x, y: cell.y, ..size })
        }
    }
}

/// 指の位置（升の左上から）から、置く所を決める。
fn target_for(r: Rect, resize: bool, pos: Point<Pixels>, grab: Point<Pixels>, col: f32, row: f32) -> Rect {
    let (x, y) = (f32::from(pos.x - grab.x), f32::from(pos.y - grab.y));
    if resize {
        let w = ((x / col).round() as i32 - r.x as i32).clamp(1, (COLS - r.x) as i32) as u8;
        let h = ((y / row).round() as i32 - r.y as i32).max(1) as u16;
        Rect { w, h, ..r }
    } else {
        let nx = ((x / col).round() as i32).clamp(0, (COLS - r.w) as i32) as u8;
        let ny = ((y / row).round() as i32).max(0) as u16;
        Rect { x: nx, y: ny, ..r }
    }
}

impl MainView {
    /// 引いている間（指が動くたび）。置く所が変わったときだけ描き直す。
    fn drag_to(&mut self, e: &DragMoveEvent<PanelDrag>, cx: &mut Context<Self>) {
        let (id, resize) = {
            let d = e.drag(cx);
            (d.id, d.resize)
        };
        let Some(r) = state(cx).read(cx).board.as_ref().and_then(|b| b.panel(id)).and_then(|p| p.at) else { return };
        let col = f32::from(e.bounds.size.width) / COLS as f32;
        let row = self.row_px;
        let pos = e.event.position - e.bounds.origin;
        let grab = match &self.live {
            Some(l) if l.id == id && l.resize == resize => l.grab,
            // 押した所（引き始めに入る）。無ければ、今の指の位置から（前の決まり）
            _ => e.drag(cx).grab.get().unwrap_or_else(|| {
                let corner = if resize {
                    point(u((r.x + r.w) as f32 * col), u(r.bottom() as f32 * row))
                } else {
                    point(u(r.x as f32 * col), u(r.y as f32 * row))
                };
                pos - corner
            }),
        };
        let target = target_for(r, resize, pos, grab, col, row);
        if self.live.as_ref().map(|l| l.target) != Some(target) {
            self.live = Some(Live { id, resize, grab, target });
            cx.notify();
        }
    }

    /// 落とした（升の上）。
    fn drop_on_grid(&mut self, d: &PanelDrag, cx: &mut Context<Self>) {
        if let Some(l) = self.live.take()
            && l.id == d.id
        {
            state(cx).update(cx, |s, cx| s.place_panel(l.id, l.target, cx));
        }
        cx.notify();
    }

    /// 列を引いている間。指の下が変わったときだけ描き直す。
    fn column_to(&mut self, e: &DragMoveEvent<ColumnDrag>, cx: &mut Context<Self>) {
        let name = e.drag(cx).name.clone();
        let row = self.row_px;
        let st = state(cx).read(cx);
        let over = st.board.as_ref().zip(st.data.as_ref()).and_then(|(b, d)| {
            let s = d.stat(&name)?;
            let pos = e.event.position - e.bounds.origin;
            let inside = e.bounds.contains(&e.event.position);
            let size = slot::for_column(0, s).size;
            let size = layout::from_legacy(0, 0, size.w, size.h);
            inside.then(|| column_target(b, size, pos, f32::from(e.bounds.size.width) / COLS as f32, row))
        });
        // 下の「新しいパネルとして下に足す」受け口の上では、升の受け口を出さない（どちらに落ちるかを 1 つにする）
        let over = over.filter(|_| !self.on_band);
        if self.col_live.as_ref().map(|l| (&l.name, l.over)) != Some((&name, over)) {
            self.col_live = Some(ColLive { name, over });
            cx.notify();
        }
    }

    /// 列を空いた所へ落とした（パネルの上なら、受け口が先に受けている）。
    fn drop_column(&mut self, d: &ColumnDrag, cx: &mut Context<Self>) {
        if let Some(Over::New(at)) = self.col_live.take().and_then(|l| l.over) {
            let name = d.name.to_string();
            state(cx).update(cx, |s, cx| s.drop_column(&name, at, cx));
        }
        cx.notify();
    }

    /// 段の高さ: 1 画面に収めるなら、落ち着いた形（引いている途中の形ではない）の段の数を、升の見えている高さに合わせる。
    /// 引いている間は変えない（指の下で升の大きさが変わると、狙った所がずれる）。
    /// 上の帯（「1 画面に収める／収まらず下へ続く」）より先に決める（後で決めると、帯が 1 回遅れて事実と食い違う）。
    pub(super) fn update_fit(&mut self, b: &Board, cx: &mut Context<Self>) {
        if self.live.is_some() || self.col_live.is_some() {
            return;
        }
        let settled: Vec<Rect> = b.panels.iter().zip(b.rects()).filter(|(p, _)| p.page == b.page).map(|(_, r)| r).collect();
        let avail = self.grid_h.get() - 2.0 * PAD;
        let depth = layout::depth(&settled);
        let fit = (!b.scroll).then(|| layout::fit_row(avail, depth)).flatten();
        self.fit_failed = !b.scroll && fit.is_none() && avail > 0.0;
        // 中身の決まったパネルは、中身より大きく伸ばさない（少ないページで、横棒の下が空白だらけにならない）
        let fit = fit.map(|row| {
            let st = state(cx).read(cx);
            let stats = st.data.as_ref().map(|d| d.stats.as_slice()).unwrap_or_default();
            let on_page = b.panels.iter().zip(b.rects()).filter(|(p, _)| p.page == b.page);
            // 1.5 倍までは画面を埋めるのを先にする（ふだんのボードは今まで通り下まで埋まる）
            row.min(gb_core::suggest::stretch_cap(on_page, stats).max(ROW_PX * 1.5))
        });
        self.row_px = fit.unwrap_or(ROW_PX);
        // 収まらなければ、パネルを低くして収める（収める型なのに溢れるのを、使う人に任せない）。同じ形・同じ大きさでは 1 度だけ
        if self.fit_failed {
            let cap = (avail / layout::FIT_MIN).floor() as u16;
            let key = (cap, depth, b.page, settled.len());
            if self.squeezed != Some(key) {
                self.squeezed = Some(key);
                cx.defer(move |cx| {
                    state(cx).update(cx, |s, cx| {
                        s.fit_to(cap, cx);
                    })
                });
            }
        }
    }

    pub(super) fn grid(
        &mut self,
        b: &Board,
        out: Option<&Arc<BoardOut>>,
        editing: Option<u64>,
        stale: bool,
        canvas_w: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // 升の外で離した物は捨てる
        if !cx.has_active_drag() {
            self.live = None;
            self.col_live = None;
            self.on_band = false;
        }
        let live = self.live.as_ref().map(|l| (l.id, l.resize));
        // 列を引いている: 列の性質と、指の下
        let col = self.col_live.as_ref().and_then(|l| {
            let s = state(cx).read(cx).data.as_ref()?.stat(&l.name)?.clone();
            Some((s, l.over))
        });
        let mut new_at = None;
        // 1 画面に収める型で、落とした後に収めて形が変わるなら、影にもその形を見せる（影＝結果）
        let cap = (self.grid_h.get() - 2.0 * PAD) / layout::FIT_MIN;
        let fit_preview = |all: Vec<Rect>, cx: &mut Context<Self>| -> Vec<Rect> {
            let page: Vec<Rect> = b.panels.iter().zip(&all).filter(|(p, _)| p.page == b.page).map(|(_, r)| *r).collect();
            if b.scroll || cap < 1.0 || layout::depth(&page) as f32 <= cap {
                return all;
            }
            let stats = state(cx).read(cx).data.as_ref().map(|d| d.stats.clone()).unwrap_or_default();
            let keep = self.live.as_ref().map(|l| l.id);
            b.squeezed(all, b.page, cap as u16, gb_core::suggest::fit_floor(&stats, keep))
        };
        let rects = match (&self.live, &col) {
            (Some(l), _) => fit_preview(b.preview(l.id, l.target), cx),
            (None, Some((s, Some(Over::New(t))))) => {
                let (all, at) = b.preview_new(slot::for_column(0, s).view, *t);
                new_at = Some(at);
                all
            }
            _ => b.rects(),
        };
        // 見ているページのパネルだけ（置き場所はページごと）
        let shown: Vec<(&Panel, Rect)> = b.panels.iter().zip(rects).filter(|(p, _)| p.page == b.page).collect();
        // 段の高さは update_fit で決めた物
        let row_px = self.row_px;
        // 足した・複製したばかりのパネルが見えていなければ、そこまで送る（1 度だけ）
        let reveal = state(cx).read(cx).reveal;
        if reveal != self.revealed
            && let Some((_, r)) = shown.iter().find(|(p, _)| Some(p.id) == reveal)
        {
            self.revealed = reveal;
            let (top, bottom) = (PAD + r.y as f32 * row_px, PAD + r.bottom() as f32 * row_px);
            let view = self.grid_h.get();
            let at = -f32::from(self.grid_scroll.offset().y);
            if top < at || bottom > at + view {
                let to = (bottom - view + PAD).max(0.0).min(top - PAD).max(0.0);
                self.grid_scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(-to)));
            }
        }
        let rows = gb_core::layout::depth(&shown.iter().map(|(_, r)| *r).collect::<Vec<_>>())
            + if live.is_some() || col.is_some() { 12 } else { 0 };
        let place = |r: &Rect| {
            div()
                .absolute()
                .left(relative(r.x as f32 / COLS as f32))
                .w(relative(r.w as f32 / COLS as f32))
                .top(u(r.y as f32 * row_px))
                .h(u(r.h as f32 * row_px))
                .pr(u(panel::GAP))
                .pb(u(panel::GAP))
        };
        let empty = shown.is_empty().then(|| empty_page(b));
        // 1 画面に収める型で、パネルが少なく下が大きく空いたら、その空きを「足せる所」として見せる
        // （伸ばして埋めると中身の下が空白だらけになる。空きのまま黙ると、何をすればよいか分からない。v0.11.0）
        let room = {
            let depth = gb_core::layout::depth(&shown.iter().map(|(_, r)| *r).collect::<Vec<_>>());
            let left = self.grid_h.get() - 2.0 * PAD - depth as f32 * row_px - panel::GAP;
            (!b.scroll && !shown.is_empty() && live.is_none() && col.is_none() && left >= 140.0).then(|| room_hint(left))
        };
        let st = state(cx).read(cx);
        let stats = st.data.as_ref().map(|d| d.stats.clone()).unwrap_or_default();
        let pans = st.pans.clone();
        let seen = panel::Seen { stats: &stats, pans: &pans, stale, rows: out.map(|o| o.rows) };
        let items = shown.into_iter().map(|(p, r)| {
            let r = &r;
            let w = (canvas_w * r.w as f32 / COLS as f32 - panel::GAP, r.h as f32 * row_px - panel::GAP);
            let o = out.and_then(|o| o.panels.iter().find(|(id, _)| *id == p.id)).map(|(_, o)| o);
            match live {
                // 動かしている物の所には、落とす先の影だけ（本体は指について動く）
                Some((id, false)) if id == p.id => place(r).child(
                    div().size_full().rounded(u(10.)).border_2().border_dashed().border_color(c(pal::ACC)).bg(alpha(pal::ACC, 0.06)),
                ),
                Some((id, true)) if id == p.id => place(r).child(
                    div().size_full().rounded(u(10.)).border_2().border_color(c(pal::ACC)).child(panel::panel(p, o, b, &seen, true, w)),
                ),
                _ => {
                    let cell = place(r).child(panel::panel(p, o, b, &seen, editing == Some(p.id), w));
                    match &col {
                        Some((s, over)) => cell.child(drop_slots(p, s, *over == Some(Over::Panel(p.id)))),
                        None => cell,
                    }
                }
            }
        });
        // 空いた所に作るパネルの影（名前つき）
        let ghost = new_at.zip(col.as_ref()).map(|(r, (s, _))| {
            place(&r).child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(u(12.))
                    .rounded(u(10.))
                    .border_2()
                    .border_dashed()
                    .border_color(c(pal::ACC))
                    .bg(alpha(pal::ACC, 0.08))
                    .text_size(u(fs::MD))
                    .text_color(c(pal::ACC))
                    .child(format!("ここに「{}」を作る", slot::for_column(0, s).title())),
            )
        });
        let area = div()
            .id("canvas")
            .relative()
            .w_full()
            .h(u(rows as f32 * row_px))
            // 引いている間は、升の目をうっすら見せる（どこに収まるかの手がかり）
            .when(live.is_some() || col.is_some(), |d| d.bg(alpha(pal::ACC, 0.025)))
            .on_drag_move(cx.listener(|me, e: &DragMoveEvent<PanelDrag>, _, cx| me.drag_to(e, cx)))
            .on_drop(cx.listener(|me, d: &PanelDrag, _, cx| me.drop_on_grid(d, cx)))
            .on_drag_move(cx.listener(|me, e: &DragMoveEvent<ColumnDrag>, _, cx| me.column_to(e, cx)))
            .on_drop(cx.listener(|me, d: &ColumnDrag, _, cx| me.drop_column(d, cx)))
            .children(items)
            .children(ghost);
        // 升の見えている高さを量る（1 画面に収める段の高さの元）。変わったら描き直す
        let seen = self.grid_h.clone();
        let measure = canvas(
            move |bounds: Bounds<gpui::Pixels>, window, _| {
                let h = f32::from(bounds.size.height);
                if (seen.get() - h).abs() > 0.5 {
                    seen.set(h);
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        // 縦に並ぶ（上にページの札）ので、高さは残りの分（h_full だと札の分だけはみ出し、1 画面に収まらない。v0.9.0 V3）
        // 列を引いている間は、下の端に「新しいパネルとして下に足す」受け口を出す（ページが詰まっていて空いた所が無くても、
        // 列から新しいパネルを作れる。2 回目の評価）
        let band = col.is_some().then(|| {
            div()
                .id("new-band")
                .flex_none()
                .mx(u(PAD))
                .mb(u(10.))
                .h(u(44.))
                .flex()
                .items_center()
                .justify_center()
                .gap(u(6.))
                .rounded(u(10.))
                .border_2()
                .border_dashed()
                .border_color(alpha(pal::ACC, 0.6))
                .bg(c(pal::PANE))
                .text_size(u(fs::MD))
                .text_color(c(pal::ACC))
                .child(icon(Ico::Plus, 14.).text_color(c(pal::ACC)))
                .child("ここへ落とすと、新しいパネルとして下に足す")
                .when(self.on_band, |d| d.bg(c(pal::ACC_SOFT)).border_color(c(pal::ACC)))
                .on_drag_move(cx.listener(|me, e: &DragMoveEvent<ColumnDrag>, _, cx| {
                    let on = e.bounds.contains(&e.event.position);
                    if me.on_band != on {
                        me.on_band = on;
                        if on && let Some(l) = me.col_live.as_mut() {
                            l.over = None;
                        }
                        cx.notify();
                    }
                }))
                .on_drop(cx.listener(|me, d: &ColumnDrag, _, cx| {
                    me.col_live = None;
                    let name = d.name.to_string();
                    state(cx).update(cx, |s, cx| s.add_panel(Some(&name), cx));
                    cx.notify();
                }))
        });
        // 上下にまだ続きがあるときは、その端に淡い影を出す（送れることと、どちらに続くかが見える。描くたびに送りの位置を見る）
        let handle = self.grid_scroll.clone();
        let shade = canvas(
            |_, _, _| {},
            move |bounds: Bounds<gpui::Pixels>, _, window, _| {
                let (at, max) = (-f32::from(handle.offset().y), f32::from(handle.max_offset().y));
                let h = gpui::px(26.);
                let ink = |a: f32| gpui::Hsla { a, ..c(pal::TXT) };
                let fade =
                    |a: f32, b: f32| gpui::linear_gradient(180., gpui::linear_color_stop(ink(a), 0.), gpui::linear_color_stop(ink(b), 1.));
                if at < max - 1.0 {
                    let r = Bounds::new(point(bounds.origin.x, bounds.bottom() - h), gpui::size(bounds.size.width, h));
                    window.paint_quad(gpui::fill(r, fade(0.0, 0.10)));
                }
                if at > 1.0 {
                    window.paint_quad(gpui::fill(Bounds::new(bounds.origin, gpui::size(bounds.size.width, h)), fade(0.08, 0.0)));
                }
            },
        )
        .absolute()
        .size_full();
        // 受け口は升の下に場所を取って置く（升に重ねると、最後のパネルの下の端と引いている札が隠れる）
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .child(measure)
                    .child(
                        div().id("grid").size_full().overflow_y_scroll().track_scroll(&self.grid_scroll).child(
                            div().pl(u(PAD)).pr(u(PAD - panel::GAP)).pt(u(PAD)).pb(u(PAD)).children(empty).child(area).children(room),
                        ),
                    )
                    .child(shade),
            )
            .children(band)
    }
}

/// 列を引いている間の、パネルの受け口。指の下のパネルだけ受け口を並べ（落とした後の言葉で）、
/// ほかの受けられるパネルは点線の縁で「ここにも入る」と知らせる。
fn drop_slots(p: &Panel, s: &gb_core::profile::ColumnStat, hovered: bool) -> impl IntoElement + use<> {
    let slots = slot::slots(p, s);
    let frame = div().absolute().top_0().left_0().right(u(panel::GAP)).bottom(u(panel::GAP)).rounded(u(10.));
    if !hovered {
        return frame.when(!slots.is_empty(), |f| f.border_1().border_dashed().border_color(alpha(pal::ACC, 0.6)));
    }
    if slots.is_empty() {
        return frame.flex().items_center().justify_center().p(u(12.)).bg(c(pal::PANE)).border_2().border_color(c(pal::LINE)).child(
            div()
                .text_size(u(fs::SM))
                .text_color(c(pal::SUB))
                .text_center()
                .child(format!("「{}」はこのパネルに入れる所がありません。空いた所へ落とすと、新しいパネルになります", s.name)),
        );
    }
    let id = p.id;
    let view = p.view;
    let zones = slots.into_iter().enumerate().map(|(i, put)| {
        let name = s.name.clone();
        // 受け口どうしの間に隙間を作らない（隙間で離すと何も起きない。2 回目の評価）。見た目の間は内側の余白で取る
        div()
            .id(("slot", i))
            .group("slot")
            .flex_1()
            .min_h_0()
            .flex()
            .py(u(3.))
            // 落とした後は、升が描き直すときに引いている物を片付ける（引くのが終わっている）
            .on_drop(move |_: &ColumnDrag, _, cx| {
                let name = name.clone();
                state(cx).update(cx, |st, cx| st.put_column(id, put, &name, cx));
            })
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .px(u(14.))
                    .rounded(u(8.))
                    .border_1()
                    .border_color(alpha(pal::ACC, 0.35))
                    .bg(alpha(pal::ACC, 0.05))
                    .group_drag_over::<ColumnDrag>("slot", |st| st.bg(alpha(pal::ACC, 0.18)).border_color(c(pal::ACC)))
                    .child(div().text_size(u(fs::XS)).text_color(c(pal::SUB)).child(put.caption(view)))
                    .child(
                        div()
                            .text_size(u(fs::MD))
                            .text_color(c(pal::ACC))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(slot::words(p, put, s)),
                    ),
            )
    });
    // どのパネルに入れるのかを見失わないよう、見出しを上に残す
    let head = div()
        .px(u(6.))
        .text_size(u(fs::SM))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(format!("「{}」へ", p.title()));
    frame.flex().flex_col().p(u(5.)).bg(c(pal::PANE)).border_2().border_color(c(pal::ACC)).child(head).children(zones)
}

/// パネルの少ないページで、下の空き（引いて落とす・足すと埋まる所）。
fn room_hint(h: f32) -> impl IntoElement {
    div()
        .h(u(h))
        .mt(u(panel::GAP))
        .mr(u(panel::GAP))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(u(10.))
        .rounded(u(12.))
        .border_1()
        .border_dashed()
        .border_color(c(pal::LINE))
        .child(icon(Ico::Plus, 18.).text_color(c(pal::FAINT)))
        .child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child("空いています。左の列をここへ引くと、その列のパネルができます"))
        .child(btn("room-add", "＋ パネルを足す").on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.add_panel(None, cx))))
}

/// 空のページの手がかり（何をすればパネルが並ぶか）。
fn empty_page(b: &Board) -> impl IntoElement + use<> {
    let others = b.page_count() > 1 && b.panels.iter().any(|p| p.page != b.page);
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(u(10.))
        .py(u(48.))
        .mr(u(panel::GAP))
        .rounded(u(10.))
        .border_1()
        .border_dashed()
        .border_color(c(pal::LINE))
        .child(div().text_size(u(fs::LG)).text_color(c(pal::TXT)).child(format!("「{}」にはまだパネルがありません", b.page_name(b.page))))
        .child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child(if others {
            "左の列を右へ引くか、列を 2 度押すか、上の「＋ パネルを足す」で足せます。ほかのページのパネルは、ページの札へ引くと移せます"
        } else {
            "左の列を右へ引くか、列を 2 度押すか、上の「＋ パネルを足す」で足せます"
        }))
        .child(btn("empty-add", "＋ パネルを足す").on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.add_panel(None, cx))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    fn r(x: u8, y: u16, w: u8, h: u16) -> Rect {
        Rect { x, y, w, h }
    }

    /// つかんだ所がずれないように動く（パネルの真ん中をつかんでも、左上へ飛ばない）。
    #[test]
    fn the_panel_follows_the_grab_point() {
        let (col, row) = (40.0, ROW_PX);
        let start = r(2, 3, 6, 5);
        let grab = point(px(100.), px(40.)); // パネルの中の所
        // 指を右へ 2 列、下へ 1 段
        let pos = point(px(2. * col + 100. + 2. * col), px(3. * row + 40. + row));
        assert_eq!(target_for(start, false, pos, grab, col, row), r(4, 4, 6, 5));
        // 升の外へ出しても、はみ出さない
        let far = point(px(-500.), px(-500.));
        assert_eq!(target_for(start, false, far, grab, col, row), r(0, 0, 6, 5));
    }

    /// ずれの物差し: 置いた所でつかんだ点がどこに来るかと、指の位置との差（px）。
    fn gap(t: Rect, grab: Point<Pixels>, pos: Point<Pixels>, col: f32, row: f32) -> (f32, f32) {
        let x = t.x as f32 * col + f32::from(grab.x) - f32::from(pos.x);
        let y = t.y as f32 * row + f32::from(grab.y) - f32::from(pos.y);
        (x.abs(), y.abs())
    }

    /// 速く引くと、最初に届いた指の動きは押した所から離れている。押した所を覚えれば、ずれは升の半分まで（升に合わせる分）。
    /// 最初の動きから求めると、その動いた分（ここでは 80px・2 列）だけずれていた（v0.6.2 まで）。
    #[test]
    fn the_grab_point_stays_under_the_finger_even_when_the_first_move_is_late() {
        let (col, row) = (60.0, ROW_PX);
        let start = r(0, 0, 6, 4);
        let pressed = point(px(60.), px(50.)); // パネルの中の押した所
        let first = pressed + point(px(80.), px(30.)); // 引き始めて最初に届いた所
        let old_grab = first - point(px(0.), px(0.)); // 前の決まり: 最初の所 − 升の左上
        for k in 0..40 {
            let pos = first + point(px(k as f32 * 23.), px(k as f32 * 11.));
            let now = target_for(start, false, pos, pressed, col, row);
            let (gx, gy) = gap(now, pressed, pos, col, row);
            assert!(gx <= col / 2. && gy <= row / 2., "押した所を覚えると升の半分まで: {gx},{gy}");
            let before = target_for(start, false, pos, old_grab, col, row);
            let (bx, _) = gap(before, pressed, pos, col, row);
            if k > 4 {
                assert!(bx >= 80. - col / 2., "前の決まりは最初に動いた分ずれる: {bx}");
            }
        }
    }

    #[test]
    fn the_corner_sets_the_size() {
        let (col, row) = (40.0, ROW_PX);
        let start = r(2, 3, 6, 5);
        let pos = point(px(12. * col), px(10. * row));
        assert_eq!(target_for(start, true, pos, point(px(0.), px(0.)), col, row), r(2, 3, 10, 7));
        // 右端を越えない
        let pos = point(px(40. * col), px(10. * row));
        assert_eq!(target_for(start, true, pos, point(px(0.), px(0.)), col, row).w, COLS - 2);
    }
}
