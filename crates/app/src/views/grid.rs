//! パネルの升（24 列 × 32px の段）。引いて動かす・角を引いて大きさを変える・キーで動かす。
//!
//! 決め（docs/DESIGN.md 10章「自由な並べ」）:
//! - 引いている間は、落とす所を影（青い枠）で見せ、ほかのパネルは落とした後の所へ先に動く（結果を先に見せる）。
//! - 引いている間は数え直さない（置き場所だけが変わる。数は同じ）。落としたときに 1 度だけ覚えに書く。
//! - 升の外で離したら、何も変えない（取り消しの手間を作らない）。

use super::panel::{self, PanelDrag};
use super::{MainView, PAD};
use crate::state::state;
use crate::theme::fs;
use crate::theme::{alpha, c, pal, u};
use crate::widgets::btn;
use gb_core::board::{Board, Panel};
use gb_core::eval::BoardOut;
use gb_core::layout::{COLS, ROW_PX, Rect};
use gpui::prelude::*;
use gpui::{Context, DragMoveEvent, Pixels, Point, div, point, relative};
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
        let row = f32::from(u(ROW_PX));
        let pos = e.event.position - e.bounds.origin;
        let grab = match &self.live {
            Some(l) if l.id == id && l.resize == resize => l.grab,
            _ => {
                let corner = if resize {
                    point(u((r.x + r.w) as f32 * col), u(r.bottom() as f32 * row))
                } else {
                    point(u(r.x as f32 * col), u(r.y as f32 * row))
                };
                pos - corner
            }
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
        if self.live.is_some() && !cx.has_active_drag() {
            self.live = None;
        }
        let live = self.live.as_ref().map(|l| (l.id, l.resize));
        let rects = match &self.live {
            Some(l) => b.preview(l.id, l.target),
            None => b.rects(),
        };
        // 見ているページのパネルだけ（置き場所はページごと）
        let shown: Vec<(&Panel, Rect)> = b.panels.iter().zip(rects).filter(|(p, _)| p.page == b.page).collect();
        let rows = gb_core::layout::depth(&shown.iter().map(|(_, r)| *r).collect::<Vec<_>>()) + if live.is_some() { 12 } else { 0 };
        let place = |r: &Rect| {
            div()
                .absolute()
                .left(relative(r.x as f32 / COLS as f32))
                .w(relative(r.w as f32 / COLS as f32))
                .top(u(r.y as f32 * ROW_PX))
                .h(u(r.h as f32 * ROW_PX))
                .pr(u(panel::GAP))
                .pb(u(panel::GAP))
        };
        let empty = shown.is_empty().then(|| empty_page(b));
        let items = shown.into_iter().map(|(p, r)| {
            let r = &r;
            let w = canvas_w * r.w as f32 / COLS as f32 - panel::GAP;
            let o = out.and_then(|o| o.panels.iter().find(|(id, _)| *id == p.id)).map(|(_, o)| o);
            match live {
                // 動かしている物の所には、落とす先の影だけ（本体は指について動く）
                Some((id, false)) if id == p.id => place(r).child(
                    div().size_full().rounded(u(10.)).border_2().border_dashed().border_color(c(pal::ACC)).bg(alpha(pal::ACC, 0.06)),
                ),
                Some((id, true)) if id == p.id => place(r).child(
                    div().size_full().rounded(u(10.)).border_2().border_color(c(pal::ACC)).child(panel::panel(p, o, b, true, stale, w)),
                ),
                _ => place(r).child(panel::panel(p, o, b, editing == Some(p.id), stale, w)),
            }
        });
        let canvas = div()
            .id("canvas")
            .relative()
            .w_full()
            .h(u(rows as f32 * ROW_PX))
            // 引いている間は、升の目をうっすら見せる（どこに収まるかの手がかり）
            .when(live.is_some(), |d| d.bg(alpha(pal::ACC, 0.025)))
            .on_drag_move(cx.listener(|me, e: &DragMoveEvent<PanelDrag>, _, cx| me.drag_to(e, cx)))
            .on_drop(cx.listener(|me, d: &PanelDrag, _, cx| me.drop_on_grid(d, cx)))
            .children(items);
        div()
            .id("grid")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .child(div().pl(u(PAD)).pr(u(PAD - panel::GAP)).pt(u(PAD)).pb(u(PAD)).children(empty).child(canvas))
    }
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
            "左の列を押すか、上の「＋ パネルを足す」で足せます。ほかのページのパネルは ⠿ を札へ引くと移せます"
        } else {
            "左の列を押すか、上の「＋ パネルを足す」で足せます"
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
