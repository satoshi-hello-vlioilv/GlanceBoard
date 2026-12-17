//! 共通の部品（同じ物は同じ形・同じ色: ボタン・切り替え・札・欄の見出し）。
//!
//! どれも `Stateful<Div>`・`Div` を返すので、呼ぶ側が `.on_click(…)`・`.tooltip(…)` などを足す。

use crate::theme::{c, fs, pal, u};
use gpui::prelude::*;
use gpui::{div, App, Div, ElementId, FontWeight, SharedString, Stateful, Window};

/// 字の説明（指を乗せると出る）。`.tooltip(tip("…"))`
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let t: SharedString = text.into();
    move |w, cx| gpui_component::tooltip::Tooltip::new(t.clone()).build(w, cx)
}

/// ボタンの形（色と指を乗せたときの見た目は、呼ぶ形ごとに 1 度だけ決める。GPUI は hover を 2 度決められない）。
fn btn_base(id: impl Into<ElementId>, label: impl IntoElement) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(u(6.))
        .h(u(30.))
        .px(u(12.))
        .border_1()
        .border_color(c(pal::LINE))
        .rounded(u(6.))
        .bg(c(pal::PANE))
        .text_color(c(pal::TXT))
        .text_size(u(fs::MD))
        .whitespace_nowrap()
        .cursor_pointer()
        .child(label)
}

/// ふつうのボタン（白地・灰の線）。
pub fn btn(id: impl Into<ElementId>, label: impl IntoElement) -> Stateful<Div> {
    btn_base(id, label).hover(|s| s.border_color(c(pal::ACC)).text_color(c(pal::ACC))).active(|s| s.bg(c(pal::ACC_SOFT)))
}

/// 主のボタン（藍地・白字。その場でいちばん押す物に 1 つだけ）。
pub fn btn_primary(id: impl Into<ElementId>, label: impl IntoElement) -> Stateful<Div> {
    btn_base(id, label)
        .bg(c(pal::ACC))
        .border_color(c(pal::ACC))
        .text_color(c(pal::PANE))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.bg(c(pal::ACC_HOVER)))
}

/// 線も地も無いボタン（パネルの見出しの ✎・× など、従の操作）。
pub fn btn_quiet(id: impl Into<ElementId>, label: impl IntoElement) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(u(26.))
        .h(u(26.))
        .px(u(6.))
        .rounded(u(6.))
        .text_color(c(pal::FAINT))
        .text_size(u(fs::MD))
        .cursor_pointer()
        .hover(|s| s.bg(c(pal::LINE2)).text_color(c(pal::TXT)))
        .child(label)
}

/// 切り替えの組の入れ物。中に `seg_btn` を並べる。
pub fn seg() -> Div {
    div().flex().flex_none().items_center().p(u(2.)).gap(u(2.)).rounded(u(8.)).bg(c(pal::LINE2))
}

/// 切り替えの 1 つ（on: 選んでいる。白地に藍の字・影の代わりに線）。
pub fn seg_btn(id: impl Into<ElementId>, label: impl IntoElement, on: bool) -> Stateful<Div> {
    let d = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(u(4.))
        .h(u(26.))
        .px(u(10.))
        .rounded(u(6.))
        .text_size(u(fs::SM))
        .whitespace_nowrap()
        .cursor_pointer()
        .border_1()
        .child(label);
    if on {
        d.bg(c(pal::PANE)).border_color(c(pal::LINE)).text_color(c(pal::ACC)).font_weight(FontWeight::SEMIBOLD)
    } else {
        d.border_color(gpui::transparent_black()).text_color(c(pal::SUB)).hover(|s| s.text_color(c(pal::TXT)))
    }
}

/// 札の種類（色の意味）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// ふつう（灰）
    Plain,
    /// 主の色（藍）: 選べる物・数
    Info,
    /// 絞っている（琥珀）
    Pick,
    /// 済んだ・新しい（青緑）
    Ok,
    /// 止まった（赤）
    Bad,
}

/// 札（小さな丸い入れ物）。
pub fn chip(id: impl Into<ElementId>, label: impl IntoElement, tone: Tone) -> Stateful<Div> {
    let (bg, line, ink) = match tone {
        Tone::Plain => (pal::SURFACE, pal::LINE, pal::SUB),
        Tone::Info => (pal::ACC_SOFT, pal::ACC_LINE, pal::ACC),
        Tone::Pick => (pal::PICK_SOFT, pal::PICK_LINE, pal::PICK_INK),
        Tone::Ok => (pal::OK_SOFT, pal::OK_SOFT, pal::OK),
        Tone::Bad => (pal::BAD_SOFT, pal::BAD_LINE, pal::BAD),
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(u(6.))
        .h(u(26.))
        .px(u(10.))
        .rounded(u(13.))
        .border_1()
        .border_color(c(line))
        .bg(c(bg))
        .text_color(c(ink))
        .text_size(u(fs::SM))
        .whitespace_nowrap()
        .child(label)
}

/// 欄の見出し（小さめ・控えの色・字間を空けない日本語向け）。
pub fn heading(text: impl Into<SharedString>) -> Div {
    div().text_size(u(fs::SM)).font_weight(FontWeight::SEMIBOLD).text_color(c(pal::SUB)).child(text.into())
}

/// 面（白地・角丸・線）。パネル・欄・窓の中身。
pub fn card() -> Div {
    div().bg(c(pal::PANE)).border_1().border_color(c(pal::LINE)).rounded(u(10.))
}

/// 列の型の印（字 1 つ。データの欄・組む窓で同じ印）。
pub fn kind_mark(k: gb_core::table::Kind) -> Div {
    use gb_core::table::Kind;
    let (t, ink, bg) = match k {
        Kind::Int | Kind::Float => ("#", pal::ACC, pal::ACC_SOFT),
        Kind::Text => ("あ", pal::SUB, pal::LINE2),
        Kind::Time => ("時", pal::OK, pal::OK_SOFT),
        Kind::Bool => ("✓", pal::PICK_INK, pal::PICK_SOFT),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(20.))
        .rounded(u(5.))
        .bg(c(bg))
        .text_color(c(ink))
        .text_size(u(fs::XS))
        .font_weight(FontWeight::BOLD)
        .child(t)
}
