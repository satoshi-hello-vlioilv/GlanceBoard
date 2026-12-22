//! 共通の部品（同じ物は同じ形・同じ色: ボタン・切り替え・札・欄の見出し）。
//!
//! どれも `Stateful<Div>`・`Div` を返すので、呼ぶ側が `.on_click(…)`・`.tooltip(…)` などを足す。

use crate::theme::{c, fs, pal, u};
use gpui::prelude::*;
use gpui::{App, Div, ElementId, FontWeight, SharedString, Stateful, Window, div, px};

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

/// 線の印（Lucide。`crate::assets`）。操作の印は字の記号ではなくこれにそろえる（字体で形が変わらない・四角に化けない）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ico {
    Edit,
    Copy,
    Close,
    Grip,
    Filter,
    Plus,
    Undo,
    Redo,
    Reload,
    Open,
    Link,
    Fit,
    Stack,
    Swap,
    Prev,
    Next,
    Latest,
    // 見せ方
    Number,
    Bar,
    Column,
    Line,
    Combo,
    Cross,
    Scatter,
    Hist,
    Gantt,
    Slicer,
    Table,
    SideClose,
    SideOpen,
    Check,
    Warn,
    Down,
    Calendar,
}

impl Ico {
    pub fn path(self) -> &'static str {
        match self {
            Ico::Edit => "gb/square-pen.svg",
            Ico::Copy => "gb/copy.svg",
            Ico::Close => "gb/x.svg",
            Ico::Grip => "gb/grip-vertical.svg",
            Ico::Filter => "gb/funnel.svg",
            Ico::Plus => "gb/plus.svg",
            Ico::Undo => "gb/undo-2.svg",
            Ico::Redo => "gb/redo-2.svg",
            Ico::Reload => "gb/refresh-cw.svg",
            Ico::Open => "gb/folder-open.svg",
            Ico::Link => "gb/link.svg",
            Ico::Fit => "gb/scaling.svg",
            Ico::Stack => "gb/rows-3.svg",
            Ico::Swap => "gb/arrow-up-down.svg",
            Ico::Prev => "gb/chevron-left.svg",
            Ico::Next => "gb/chevron-right.svg",
            Ico::Latest => "gb/chevrons-right.svg",
            Ico::Number => "gb/hash.svg",
            Ico::Bar => "gb/chart-bar.svg",
            Ico::Column => "gb/chart-column.svg",
            Ico::Line => "gb/chart-line.svg",
            Ico::Combo => "gb/chart-no-axes-combined.svg",
            Ico::Cross => "gb/grid-3x3.svg",
            Ico::Scatter => "gb/chart-scatter.svg",
            Ico::Hist => "gb/chart-histogram.svg",
            Ico::Gantt => "gb/chart-gantt.svg",
            Ico::Slicer => "gb/list-filter.svg",
            Ico::Table => "gb/table.svg",
            Ico::SideClose => "gb/panel-left-close.svg",
            Ico::SideOpen => "gb/panel-left-open.svg",
            Ico::Check => "gb/check.svg",
            Ico::Warn => "gb/circle-alert.svg",
            Ico::Down => "gb/chevron-down.svg",
            Ico::Calendar => "gb/calendar.svg",
        }
    }

    /// 見せ方の印。
    pub fn of_view(v: gb_core::board::View) -> Self {
        use gb_core::board::View;
        match v {
            View::Kpi => Ico::Number,
            View::Bar => Ico::Bar,
            View::Column => Ico::Column,
            View::Line => Ico::Line,
            View::Combo => Ico::Combo,
            View::Cross => Ico::Cross,
            View::Scatter => Ico::Scatter,
            View::Hist => Ico::Hist,
            View::Gantt => Ico::Gantt,
            View::Slicer => Ico::Slicer,
            View::Table => Ico::Table,
        }
    }
}

/// 印（大きさは px。色は控えの灰。変えるときは呼ぶ側が `.text_color(…)`。SVG は親の字の色を継がない）。
pub fn icon(i: Ico, size: f32) -> gpui::Svg {
    gpui::svg().path(i.path()).flex_none().size(u(size)).text_color(c(pal::SUB))
}

/// 印と字（ボタンの中身）。ink は印の色（字の色とそろえる）。
pub fn labeled(i: Ico, text: impl Into<SharedString>, ink: u32) -> Div {
    div().flex().items_center().gap(u(6.)).child(icon(i, 15.).text_color(c(ink))).child(text.into())
}

/// 印だけのボタン（線も地も無い。指を乗せると地が付く）。説明は呼ぶ側が `.tooltip(…)` で。
pub fn btn_icon(id: impl Into<ElementId>, i: Ico) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(28.))
        .rounded(u(6.))
        .cursor_pointer()
        .hover(|s| s.bg(c(pal::LINE2)))
        .child(icon(i, 16.))
}

/// 選ぶ箱（選んだら ink で塗り、白い線の印）。字の ☑ ☐ ✓ は字体で形が変わり、古く見えるので、部品にそろえる。
pub fn check_box(on: bool, ink: u32, size: f32) -> Div {
    div()
        .size(u(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(4.))
        .border_1()
        .border_color(c(if on { ink } else { pal::REST }))
        .bg(c(if on { ink } else { pal::PANE }))
        .when(on, |d| d.child(icon(Ico::Check, size - 4.).text_color(c(pal::PANE))))
}

/// 開く窓（Popover）のきっかけ。開いている間は枠を藍にする（どの物の窓かが分かる）。
#[derive(IntoElement)]
pub struct Trigger {
    el: Stateful<Div>,
    open: bool,
    tip: Option<SharedString>,
}

impl Trigger {
    pub fn new(el: Stateful<Div>) -> Self {
        Self { el, open: false, tip: None }
    }

    /// 吹き出し（窓を開いている間は出さない: 開いた窓の上に重なる。v0.11.0 の評価）。
    pub fn tip(mut self, text: impl Into<SharedString>) -> Self {
        self.tip = Some(text.into());
        self
    }
}

impl gpui_component::Selectable for Trigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }
    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Trigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let tip_text = self.tip.filter(|_| !self.open);
        self.el.when(self.open, |d| d.border_color(c(pal::ACC)).bg(c(pal::ACC_SOFT))).when_some(tip_text, |d, t| d.tooltip(tip(t)))
    }
}

/// 選んだときにすること。
pub type Act = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// 選ぶ窓の 1 行。
pub struct Choice {
    /// 見出しの行（押せない。一覧を組に分ける）
    pub head: bool,
    pub label: SharedString,
    /// 列の型の印（列を選ぶとき）
    pub kind: Option<gb_core::table::Kind>,
    /// 右の控え（種類の数など）
    pub note: Option<String>,
    pub on: bool,
    pub act: Act,
}

impl Choice {
    pub fn new(label: impl Into<SharedString>, on: bool, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self { head: false, label: label.into(), kind: None, note: None, on, act: std::rc::Rc::new(act) }
    }
    /// 一覧の組の見出し（押せない）。
    pub fn heading(label: impl Into<SharedString>) -> Self {
        Self { head: true, ..Self::new(label, false, |_, _| {}) }
    }
    pub fn kind(mut self, k: gb_core::table::Kind) -> Self {
        self.kind = Some(k);
        self
    }
    pub fn note(mut self, n: impl Into<String>) -> Self {
        self.note = Some(n.into());
        self
    }
}

/// 1 つを選ぶ欄（Web の select と同じ形: 今の値と ▾ を見せ、押すと一覧の窓。札を並べないので、選ぶ物が多くても欄は 1 行）。
/// placeholder: 何も選んでいないときの字。
pub fn select(id: impl Into<ElementId>, placeholder: &str, choices: Vec<Choice>) -> gpui_component::popover::Popover {
    let id: ElementId = id.into();
    let current = choices.iter().find(|c| c.on);
    let (label, kind) = current.map_or((SharedString::from(placeholder.to_string()), None), |c| (c.label.clone(), c.kind));
    let picked = current.is_some();
    let trigger = div()
        .id(id.clone())
        .flex()
        .items_center()
        .gap(u(8.))
        .w_full()
        .h(u(34.))
        .px(u(10.))
        .rounded(u(8.))
        .border_1()
        .border_color(c(pal::LINE))
        .bg(c(pal::PANE))
        .cursor_pointer()
        .hover(|s| s.border_color(c(pal::ACC_LINE)))
        .children(kind.map(kind_mark))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(u(fs::MD))
                .text_color(c(if picked { pal::TXT } else { pal::FAINT }))
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(label),
        )
        .child(icon(Ico::Down, 15.).text_color(c(pal::FAINT)));
    menu(id, Trigger::new(trigger), choices).trigger_style(gpui::StyleRefinement::default().w_full())
}

/// 窓に一覧を出す（select と、上の帯の期間などで同じ形）。押すと選んで閉じる。
pub fn menu(id: ElementId, trigger: Trigger, choices: Vec<Choice>) -> gpui_component::popover::Popover {
    menu_with(id, trigger, choices, None)
}

/// 窓の右に添える物（期間の暦など）。
pub type Side = std::rc::Rc<dyn Fn(&mut Window, &mut App) -> gpui::AnyElement>;

/// menu に、右に添える物をつけた形（Web の期間の選び方: 左に決まった期間、右に暦）。
pub fn menu_with(id: ElementId, trigger: Trigger, choices: Vec<Choice>, side: Option<Side>) -> gpui_component::popover::Popover {
    let choices = std::rc::Rc::new(choices);
    gpui_component::popover::Popover::new(id).trigger(trigger).content(move |_, window, cx| {
        let pop = cx.entity().downgrade();
        let list = div().id("menu").flex().flex_col().gap(u(1.)).min_w(u(220.)).max_h(u(420.)).overflow_y_scroll().children(
            choices.iter().enumerate().map(|(i, ch)| {
                if ch.head {
                    return div()
                        .id(("choice", i))
                        .px(u(8.))
                        .pt(u(if i == 0 { 2. } else { 10. }))
                        .pb(u(4.))
                        .text_size(u(fs::XS))
                        .text_color(c(pal::FAINT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(ch.label.clone());
                }
                let act = ch.act.clone();
                let pop = pop.clone();
                div()
                    .id(("choice", i))
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .h(u(32.))
                    .px(u(8.))
                    .rounded(u(6.))
                    .cursor_pointer()
                    .text_size(u(fs::MD))
                    .when(ch.on, |d| d.bg(c(pal::ACC_SOFT)).text_color(c(pal::ACC)).font_weight(FontWeight::SEMIBOLD))
                    .when(!ch.on, |d| d.text_color(c(pal::TXT)).hover(|s| s.bg(c(pal::SURFACE))))
                    .children(ch.kind.map(kind_mark))
                    .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().child(ch.label.clone()))
                    .children(ch.note.clone().map(|n| div().flex_none().text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(n)))
                    .child(div().w(u(16.)).flex_none().when(ch.on, |d| d.child(icon(Ico::Check, 14.).text_color(c(pal::ACC)))))
                    .on_click(move |_, window, cx| {
                        act(window, cx);
                        if let Some(p) = pop.upgrade() {
                            p.update(cx, |s, cx| s.dismiss(window, cx));
                        }
                    })
            }),
        );
        match &side {
            Some(f) => {
                div().flex().gap(u(12.)).child(list).child(div().w(px(1.)).bg(c(pal::LINE2))).child(f(window, cx)).into_any_element()
            }
            None => list.into_any_element(),
        }
    })
}
