//! ページの札（升の上の帯）。押して移る・二度押しか ▾ で名前・並べ替え・外す。パネルの ⠿ を札へ引くと、そのページへ移る。
//!
//! 決め（docs/DESIGN.md 10章「v0.3.1 でしたこと」）:
//! - 絞り込みと期間はボード全体に効くので、帯はその下・升のすぐ上に置く（効く範囲を並びで示す）。
//! - 札には、そのページのパネルの数を添える（開かずに、どこに何があるかの手がかり）。
//! - 1 ページでも札を出す（ページという物があることを、使う前から見せる）。
//! - 外すのは確かめずに外し、知らせから元に戻せる（確かめの窓で手を止めない）。

use super::MainView;
use super::panel::PanelDrag;
use crate::state::state;
use crate::theme::{c, fs, pal, u};
use crate::widgets::{Ico, btn, btn_icon, btn_quiet, heading, icon, labeled, seg, seg_btn, tip};
use gb_core::board::Board;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, FontWeight, Pixels, Point, div, px};
use gpui_component::input::Input;

/// 窓の幅。
const WIDTH: f32 = 300.0;

/// 開いているページの窓（名前・並べ替え・外す）。
pub(super) struct PageMenu {
    pub page: u16,
    pub at: Option<Point<Pixels>>,
}

impl MainView {
    /// ページの窓を開く（名前の欄に指を置き、今の名前を入れておく）。
    pub fn open_page_menu(&mut self, page: u16, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        self.page_menu = Some(PageMenu { page, at });
        self.picker = None;
        self.linker = None;
        self.tables_open = false;
        self.pending_page = true;
        cx.notify();
    }

    /// 升の上のページの札。右の端に、1 画面に収める・下へ積むの切り替え。
    /// ページの札（期間の帯の右に並べる。上の帯を 2 段にして升を広く取る。v0.10.0）と、1 画面に収める／下へ積む。
    pub(super) fn page_tabs(&self, b: &Board, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let n = b.page_count();
        let moving = n > 1 && self.live.as_ref().is_some_and(|l| !l.resize());
        let tabs = (0..n).map(|i| {
            let on = i == b.page;
            let count = b.on_page(i).count();
            let label = div()
                .flex()
                .items_baseline()
                .gap(u(5.))
                .child(div().when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).child(b.page_name(i)))
                .child(div().text_size(u(fs::XS)).text_color(c(if on { pal::ACC } else { pal::FAINT })).child(format!("{count} 枚")));
            seg_btn(("page", i as usize), label, on)
                .when(on, |d| d.pr(u(2.)))
                // ページの窓を開いている間は吹き出しを出さない（窓の見出しに重なる）
                .when(self.page_menu.is_none(), |d| {
                    d.tooltip(tip(if on {
                        "このページ（二度押しで名前・並べ替え・削除）"
                    } else if n > 1 {
                        "押してこのページへ（Ctrl+PageUp / PageDown でも移れます）"
                    } else {
                        "押してこのページへ"
                    }))
                })
                .when(on, |d| {
                    d.child(
                        btn_quiet(("page-menu", i as usize), "▾")
                            .min_w(u(20.))
                            .h(u(20.))
                            .when(self.page_menu.is_none(), |d| d.tooltip(tip("名前・並べ替え・削除")))
                            .on_click(cx.listener(move |me, e: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                me.open_page_menu(i, Some(e.position()), cx)
                            })),
                    )
                })
                .on_click(cx.listener(move |me, e: &ClickEvent, _, cx| {
                    if e.click_count() >= 2 {
                        me.open_page_menu(i, Some(e.position()), cx);
                    } else {
                        state(cx).update(cx, |s, cx| s.set_page(i, cx));
                    }
                }))
                // パネルを札へ落とすと、そのページへ移る
                .drag_over::<PanelDrag>(move |s, d, _, _| if d.resize || on { s } else { s.bg(c(pal::ACC_SOFT)).text_color(c(pal::ACC)) })
                .on_drop(move |d: &PanelDrag, _, cx| {
                    if !d.resize {
                        state(cx).update(cx, |s, cx| s.move_panel_to_page(d.id, i, cx))
                    }
                })
        });
        // 左の絞り込み（どの行を数えるか）と、ここ（ボードをどう並べて見るか）は役目が違うので、
        // 線と小さな見出しで区切って別の組に見せる（v0.11.0 の評価: 帯の中で役目が混ざって見える）
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(8.))
            .pl(u(12.))
            .border_l_1()
            .border_color(c(pal::LINE))
            .when(!self.narrow && !moving, |d| d.child(div().text_size(u(fs::XS)).text_color(c(pal::FAINT)).child("ボードの見せ方")))
            .when(moving, |d| d.child(div().text_size(u(fs::SM)).text_color(c(pal::ACC)).child("札へ落とすと、そのページへ移ります")))
            .child(seg().children(tabs))
            .child(
                btn_icon("add-page", Ico::Plus)
                    .tooltip(tip("ページを足す（見る物ごとにボードを分ける。絞り込みは全ページに効く）"))
                    .on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.add_page(cx))),
            )
            .child(div().w(px(1.)).h(u(22.)).bg(c(pal::LINE)))
            .child(fit_switch(b.scroll, self.fit_failed, self.narrow))
    }

    /// ページの窓（名前・並べ替え・外す）。
    pub(super) fn page_menu_view(&self, b: &Board, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let m = self.page_menu.as_ref()?;
        let (page, n) = (m.page, b.page_count());
        if page >= n {
            return None;
        }
        let close = btn_icon("page-x", Ico::Close).tooltip(tip("閉じる（Esc）")).on_click(cx.listener(|me, _, _, cx| {
            me.page_menu = None;
            cx.notify();
        }));
        let head = div()
            .flex()
            .items_center()
            .gap(u(8.))
            .px(u(14.))
            .h(u(46.))
            .child(div().flex_1().text_size(u(fs::LG)).font_weight(FontWeight::SEMIBOLD).child("ページ"))
            .child(close);
        let (left, right) = (self.shift_listener(page, -1, n, cx), self.shift_listener(page, 1, n, cx));
        let order = div()
            .flex()
            .items_center()
            .gap(u(6.))
            .child(heading("並び").flex_1())
            .child(btn("page-left", "← 左へ").when(page == 0, |d| d.opacity(0.4)).when(page > 0, |d| d.on_click(left)))
            .child(btn("page-right", "右へ →").when(page + 1 >= n, |d| d.opacity(0.4)).when(page + 1 < n, |d| d.on_click(right)));
        let count = b.on_page(page).count();
        let remove = (n > 1).then(|| {
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(u(8.))
                .pt(u(12.))
                .border_t_1()
                .border_color(c(pal::LINE2))
                .child(div().text_size(u(fs::XS)).text_color(c(pal::SUB)).child(if count == 0 {
                    "知らせから元に戻せます".to_string()
                } else {
                    format!("パネル {count} 枚も外れます（知らせから元に戻せます）")
                }))
                .child(btn("page-drop", "このページを削除").text_color(c(pal::BAD)).on_click(cx.listener(move |me, _, _, cx| {
                    me.page_menu = None;
                    state(cx).update(cx, |s, cx| s.remove_page(page, cx));
                })))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(u(12.))
            .px(u(14.))
            .pb(u(14.))
            .child(div().flex().flex_col().gap(u(4.)).child(heading("名前")).child(Input::new(&self.page_title).cleanable(true)))
            .child(order)
            .children(remove);
        let card = super::popover("page-menu", WIDTH).child(head).child(body).child(div().h(px(0.)));
        Some(super::floating(card, m.at))
    }

    /// ページを隣と入れ替える（窓は動いたページに付いていく）。
    fn shift_listener(
        &self,
        page: u16,
        by: i32,
        n: u16,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        cx.listener(move |me: &mut MainView, _: &ClickEvent, _, cx| {
            state(cx).update(cx, |s, cx| s.shift_page(page, by, cx));
            if let Some(m) = me.page_menu.as_mut() {
                m.page = (m.page as i32 + by).clamp(0, n as i32 - 1) as u16;
            }
            cx.notify();
        })
    }
}

/// 1 画面に収める（段の高さを画面に合わせる）か、下へ積む（段の高さを決めて、はみ出た分は下へ送る）か。
/// failed: 1 画面に収めようとして、段が細かくなりすぎるので下へ続けている。選んだ印のまま黙らず、琥珀で「下へ続く」と見せる
/// （選んだ物と見えている物が食い違わない。v0.10.0）。
/// compact: 狭い窓では印だけにする（言葉は吹き出し）。
fn fit_switch(scroll: bool, failed: bool, compact: bool) -> impl IntoElement {
    let set = |v: bool| move |_: &ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| state(cx).update(cx, |s, cx| s.set_scroll(v, cx));
    let over = failed && !scroll;
    // 収まらないことは、切り替えの字を替えずに、横の小さな知らせで言う（押せる物と、今の様子を見分けられるように）。
    // 知らせは仕組みではなく次の手を言い、押せばその手になる（下へ積むへ切り替える。v0.11.0）。狭い窓でも字を残す
    let status = over.then(|| {
        div()
            .id("fit-over")
            .flex()
            .flex_none()
            .items_center()
            .gap(u(5.))
            .h(u(26.))
            .px(u(10.))
            .rounded_full()
            .bg(c(pal::PICK_SOFT))
            .border_1()
            .border_color(c(pal::PICK_SOFT))
            .text_size(u(fs::SM))
            .text_color(c(pal::PICK_INK))
            .cursor_pointer()
            .hover(|s| s.border_color(c(pal::PICK)))
            .child(icon(Ico::Warn, 13.).text_color(c(pal::PICK)))
            .child(if compact { "入りきらない" } else { "入りきらない分は下へ" })
            .when(!compact, |d| d.child(div().text_color(c(pal::PICK)).child("·")).child(div().font_weight(FontWeight::SEMIBOLD).child("下へ積むにする")))
            .tooltip(tip(
                "パネルが多く、読める高さでは 1 画面に入りません。押すと「下へ積む」に切り替えます（パネルを減らすか、ページに分けても収まります）",
            ))
            .on_click(set(true))
    });
    div().flex().items_center().gap(u(8.)).children(status).child(
        seg()
            .child(
                seg_btn(
                    "fit",
                    labeled(Ico::Fit, if compact { "" } else { "1 画面に収める" }, if scroll { pal::SUB } else { pal::ACC }),
                    !scroll,
                )
                .tooltip(tip("1 画面に収める: パネルの高さを画面に合わせ、ボード全体を 1 画面で見る（大きさは升の割合のまま）"))
                .on_click(set(false)),
            )
            .child(
                seg_btn(
                    "stack",
                    labeled(Ico::Stack, if compact { "" } else { "下へ積む" }, if scroll { pal::ACC } else { pal::SUB }),
                    scroll,
                )
                .tooltip(tip("下へ積む: パネルの高さを決めて、いくつでも下へ積む（はみ出した分は下へ送って見る）"))
                .on_click(set(true)),
            ),
    )
}
