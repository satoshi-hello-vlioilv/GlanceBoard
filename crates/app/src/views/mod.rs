//! 画面の枠組み（上の帯・絞り込みの帯・左のデータの欄・パネルの升・右の組む欄・下の知らせ）。
//!
//! 目の流れ（docs/DESIGN.md「並び」）: 左上の「何を見ているか」→ 絞り込みの帯「いつの・どれを」→ 数字の段 → グラフ → 明細。
//! よく使う操作は見える所に置き、キーでも同じ事ができる（Ctrl+O 開く・F5 読み直す・Ctrl+N パネルを足す・Esc 閉じる）。

pub mod charts;
pub mod combo;
mod cross;
pub mod editor;
mod gantt;
mod grid;
mod link;
mod pages;
pub mod panel;
mod picker;
mod scatter;
mod slicer;
pub mod splash;
pub mod welcome;

use crate::state::{AppState, Data, Note, state};
use crate::theme::{Nums, alpha, c, fs, pal, u};
use crate::widgets::{self, Choice, Ico, Tone, btn, btn_icon, btn_primary, btn_quiet, chip, heading, icon, kind_mark, labeled, tip};
use gb_core::board::{Board, Period};
use gb_core::eval::BoardOut;
use gb_core::profile::ColumnStat;
use gb_core::table::Kind;
use gpui::AnimationExt as _;
use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Context, Div, Entity, ExternalPaths, FocusHandle, FontWeight, Image, KeyBinding, PathPromptOptions, Pixels, Point,
    Stateful, Window, actions, anchored, deferred, div, img, point, px,
};
use gpui_component::input::{InputEvent, InputState};
use std::sync::Arc;

actions!(
    gb,
    [
        OpenFile, Reload, AddPanel, AddFilter, CloseTop, MoveLeft, MoveRight, MoveUp, MoveDown, Wider, Narrower, Taller, Shorter, PrevPage,
        NextPage, Undo, Redo
    ]
);

const CONTEXT: &str = "GbMain";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-o", OpenFile, Some(CONTEXT)),
        KeyBinding::new("f5", Reload, Some(CONTEXT)),
        KeyBinding::new("ctrl-r", Reload, Some(CONTEXT)),
        KeyBinding::new("ctrl-n", AddPanel, Some(CONTEXT)),
        KeyBinding::new("ctrl-f", AddFilter, Some(CONTEXT)),
        KeyBinding::new("escape", CloseTop, Some(CONTEXT)),
        KeyBinding::new("ctrl-pageup", PrevPage, Some(CONTEXT)),
        KeyBinding::new("ctrl-pagedown", NextPage, Some(CONTEXT)),
        // 字を打っている欄の中では、欄の Ctrl+Z（打った字を戻す）が先に効く
        KeyBinding::new("ctrl-z", Undo, Some(CONTEXT)),
        KeyBinding::new("ctrl-y", Redo, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-z", Redo, Some(CONTEXT)),
        // 組んでいるパネルを動かす・大きさを変える
        KeyBinding::new("left", MoveLeft, Some(CONTEXT)),
        KeyBinding::new("right", MoveRight, Some(CONTEXT)),
        KeyBinding::new("up", MoveUp, Some(CONTEXT)),
        KeyBinding::new("down", MoveDown, Some(CONTEXT)),
        KeyBinding::new("shift-right", Wider, Some(CONTEXT)),
        KeyBinding::new("shift-left", Narrower, Some(CONTEXT)),
        KeyBinding::new("shift-down", Taller, Some(CONTEXT)),
        KeyBinding::new("shift-up", Shorter, Some(CONTEXT)),
    ]);
}

/// 元に戻す・やり直すの 2 つのボタン。説明に「何が戻るか」を書き、戻せる物が無いときは淡くする。
/// compact: 狭い窓では印だけ（何を戻すかは吹き出し）。
fn history_buttons(cx: &App, compact: bool) -> impl IntoElement + use<> {
    // 字のついたボタン（↶ だけでは何のボタンか思い出させる。隣の「↻ 読み直す」と同じ形で、見つけやすく押しやすく。v0.6.1 R2）。
    // 戻せる物が無いときは淡く（押しても何も起きないことが先に見える）
    let s = state(cx).read(cx);
    let one = |id: &'static str,
               label: (Ico, &'static str),
               what: Option<&str>,
               verb: &str,
               keys: &str,
               f: fn(&mut AppState, &mut Context<AppState>)| {
        let on = what.is_some();
        let words = what.map_or(format!("{verb}変更はありません"), |w| format!("{verb}: {w}（{keys}）"));
        btn_quiet(id, labeled(label.0, if compact { "" } else { label.1 }, pal::SUB))
            .h(u(30.))
            .px(u(8.))
            .when(!on, |b| b.opacity(0.4).cursor_default())
            .tooltip(tip(words))
            .on_click(move |_, _, cx| {
                if on {
                    state(cx).update(cx, f)
                }
            })
    };
    div().flex().gap(u(4.)).child(one("undo", (Ico::Undo, "戻す"), s.next_undo(), "元に戻す", "Ctrl+Z", AppState::undo)).child(one(
        "redo",
        (Ico::Redo, "やり直す"),
        s.next_redo(),
        "やり直す",
        "Ctrl+Y",
        AppState::redo,
    ))
}

/// ファイルを選ぶ窓を出して、選んだ物を開く。
pub fn pick_file(cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("開く".into()) });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = rx.await
            && let Some(p) = paths.into_iter().next()
        {
            cx.update(|cx| state(cx).update(cx, |s, cx| s.open(p, cx)));
        }
    })
    .detach();
}

/// 組んでいるパネルを升の単位で動かす・大きさを変える（キー）。組んでいないときは何もしない。
fn nudge(cx: &mut App, by: (i32, i32, i32, i32)) {
    let st = state(cx);
    if let Some(id) = st.read(cx).editing {
        st.update(cx, |s, cx| s.nudge_panel(id, by, cx));
    }
}

/// 落とされたファイル（読める物の最初の 1 つ）を開く。
fn open_dropped(paths: &ExternalPaths, cx: &mut App) {
    let pick = paths.paths().iter().find(|p| gb_core::load::kind_of(p).is_some()).or(paths.paths().first()).cloned();
    if let Some(p) = pick {
        state(cx).update(cx, |s, cx| s.open(p, cx));
    }
}

/// 左の欄の幅・升の外の余白。
const SIDE_W: f32 = 252.0;
/// 畳んだ左の欄（列の印だけを縦に並べる。引いて使うのは同じ）
const SIDE_RAIL: f32 = 48.0;
/// 狭い窓で組む欄を開いて、自動で細くした左の欄（印と名前。名前が無いと、どの列を引くのか分からない）
const SIDE_NAMED: f32 = 148.0;
const PAD: f32 = 20.0;

/// 列の控えの言葉（データの欄）。
fn column_note(s: &ColumnStat) -> String {
    let mut t = match s.kind {
        Kind::Time => match (s.min, s.max) {
            (Some(a), Some(z)) => gb_core::time::date_span(a as i64, z as i64),
            _ => "日時".into(),
        },
        Kind::Bool => "はい/いいえ".into(),
        _ if s.identifier => format!("番号らしい · {} 種類", grouped(s.distinct)),
        _ if s.categorical => format!("{} 種類", s.distinct),
        Kind::Int | Kind::Float => match (s.min, s.max) {
            (Some(a), Some(z)) => format!("{}〜{}", gb_core::fmt::compact(a), gb_core::fmt::compact(z)),
            _ => "数".into(),
        },
        Kind::Text => format!("{}{} 種類", grouped(s.distinct), if s.distinct_capped { "+" } else { "" }),
    };
    if s.nulls > 0 {
        t.push_str(&format!(" · 空 {}", grouped(s.nulls)));
    }
    t
}

/// 浮かぶ窓の札（「＋ 絞る」「＋ つなぐ」で同じ形）。
fn popover(id: &'static str, width: f32) -> Stateful<Div> {
    div()
        .id(id)
        .w(u(width))
        .max_h(u(660.))
        .flex()
        .flex_col()
        .bg(c(pal::PANE))
        .border_1()
        .border_color(c(pal::LINE))
        .rounded(u(12.))
        .shadow_lg()
        .occlude()
}

/// 押した所のすぐ下に浮かべる（キーで開いたら左上）。押した物と窓が離れないように。
fn floating(card: impl IntoElement, at: Option<Point<Pixels>>) -> impl IntoElement {
    let at = at.map(|a| point(a.x - u(24.), a.y + u(16.))).unwrap_or(point(u(PAD), u(56. + 52.)));
    deferred(anchored().position(at).snap_to_window_with_margin(u(8.)).child(card)).with_priority(1)
}

fn grouped(n: usize) -> String {
    gb_core::fmt::grouped(n as f64, 0)
}

/// 「＋」で足すパネルの言葉（データの欄の列）。
fn add_words(s: &ColumnStat) -> &'static str {
    match s.kind {
        Kind::Time => "この列で件数の推移を足す",
        Kind::Bool => "「はい」の割合の数字を足す",
        _ if s.identifier => "種類の数の数字を足す",
        Kind::Int | Kind::Float if !s.categorical => "合計の数字を足す",
        _ => "この列ごとの横棒を足す",
    }
}

pub struct MainView {
    icon: Arc<Image>,
    title: Entity<InputState>,
    title_for: Option<u64>,
    tables_open: bool,
    focus: FocusHandle,
    /// 引いている最中のパネル
    live: Option<grid::Live>,
    /// 引いている最中の列（左の欄から）と、それが下の「新しいパネルとして下に足す」受け口の上にあるか
    col_live: Option<grid::ColLive>,
    on_band: bool,
    /// 升の段の高さ（px。1 画面に収めるときは画面に合わせる）と、升の見えている高さ（描いた後に量る）
    row_px: f32,
    grid_h: std::rc::Rc<std::cell::Cell<f32>>,
    /// 1 画面に収めようとして、収まらなかった（段が細かくなりすぎるので下へ積んでいる）
    fit_failed: bool,
    /// 収まらないので低くした時の（段の上限・段の数・ページ・枚数）。同じ形で何度も低くしない
    squeezed: Option<(u16, u16, u16, usize)>,
    /// 升の縦の送り（足したパネルまで送る）と、もう送って見せたパネル
    grid_scroll: gpui::ScrollHandle,
    revealed: Option<u64>,
    /// 左の欄（データの列）を開いているか。畳むと升が広くなる
    side_open: bool,
    /// この描きで左の欄を開いて見せるか（開いていても、狭い窓で組む欄を開いている間は畳んで升の幅を残す）
    side_now: bool,
    /// 組む欄を開いている間に、畳まれた左の欄を人が開いた（その間は自動で畳まない）
    side_kept: bool,
    /// 押して選んだ列（その行の下に、パネルにする・絞るを出す）
    col_open: Option<usize>,
    /// 窓が狭い（論理 1500px 未満）。絞り込みの帯の言葉を短くし、2 段に折り返さない
    narrow: bool,
    /// 「＋ 絞る」の窓と、その字の欄（探す・下限・上限）
    picker: Option<picker::Picker>,
    /// 「＋ つなぐ」の窓
    linker: Option<link::Linker>,
    /// ページの窓と、その名前の欄
    page_menu: Option<pages::PageMenu>,
    page_title: Entity<InputState>,
    /// 期間を範囲で選ぶ暦（期間の窓の右）
    period_cal: Entity<gpui_component::calendar::CalendarState>,
    find: Entity<InputState>,
    lo: Entity<InputState>,
    hi: Entity<InputState>,
    /// 字の欄を空にする・指を置く（窓のある所でしかできないので、次に描くときに）
    pending_clear: bool,
    pending_focus: bool,
    pending_page: bool,
}

impl MainView {
    pub fn new(icon: Arc<Image>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("例: 今月の出来高"));
        cx.subscribe(&title, |me: &mut MainView, input, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change)
                && let Some(id) = me.title_for
            {
                let v = input.read(cx).value().to_string();
                state(cx).update(cx, |s, cx| {
                    if s.board.as_ref().and_then(|b| b.panel(id)).is_some_and(|p| p.title != v) {
                        s.update_panel(id, cx, |p| p.title = v)
                    }
                });
            }
        })
        .detach();
        cx.observe(&state(cx), |_, _, cx| cx.notify()).detach();
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("探す"));
        let lo = cx.new(|cx| InputState::new(window, cx).placeholder("空なら下は決めない"));
        let hi = cx.new(|cx| InputState::new(window, cx).placeholder("空なら上は決めない"));
        cx.subscribe(&find, |me: &mut MainView, _, e: &InputEvent, cx| match e {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => me.picker_enter(cx),
            _ => {}
        })
        .detach();
        for i in [&lo, &hi] {
            cx.subscribe(i, |me: &mut MainView, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    me.picker_enter(cx)
                }
            })
            .detach();
        }
        let page_title = cx.new(|cx| InputState::new(window, cx).placeholder("例: 品質"));
        cx.subscribe(&page_title, |me: &mut MainView, input, e: &InputEvent, cx| match e {
            InputEvent::Change => {
                let Some(page) = me.page_menu.as_ref().map(|m| m.page) else { return };
                let v = input.read(cx).value().to_string();
                state(cx).update(cx, |s, cx| {
                    if s.board.as_ref().is_some_and(|b| b.page_name(page) != v.trim() && !v.trim().is_empty()) {
                        s.rename_page(page, &v, cx)
                    }
                });
            }
            InputEvent::PressEnter { .. } => {
                me.page_menu = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        // 期間の暦: 始めの日と終わりの日を押すと、その範囲（終わりの日を含む）を期間にする
        let period_cal = cx.new(|cx| {
            let mut st = gpui_component::calendar::CalendarState::new(window, cx);
            st.set_date(gpui_component::calendar::Date::Range(None, None), window, cx);
            st
        });
        cx.subscribe(&period_cal, |_: &mut MainView, _, e: &gpui_component::calendar::CalendarEvent, cx| {
            let gpui_component::calendar::CalendarEvent::Selected(gpui_component::calendar::Date::Range(Some(a), Some(z))) = e else {
                return;
            };
            let day = |d: &jiff::civil::Date| gb_core::time::parse(&d.to_string());
            if let (Some(from), Some(last)) = (day(a), day(z)) {
                let p = Period::Range { from, to: last + gb_core::time::DAY };
                state(cx).update(cx, |s, cx| s.set_period(p, cx));
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        MainView {
            icon,
            title,
            title_for: None,
            tables_open: false,
            focus,
            live: None,
            col_live: None,
            on_band: false,
            row_px: gb_core::layout::ROW_PX,
            grid_h: Default::default(),
            fit_failed: false,
            squeezed: None,
            grid_scroll: gpui::ScrollHandle::new(),
            revealed: None,
            side_open: true,
            side_now: true,
            side_kept: false,
            col_open: None,
            narrow: false,
            picker: None,
            linker: None,
            page_menu: None,
            page_title,
            period_cal,
            find,
            lo,
            hi,
            pending_clear: false,
            pending_focus: false,
            pending_page: false,
        }
    }

    fn topbar(
        &self,
        busy: Option<&str>,
        computing: bool,
        d: &Data,
        note: Option<Note>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let multi = d.info.tables.len() > 1;
        let source = div()
            .id("source")
            .flex()
            .items_center()
            .gap(u(8.))
            .h(u(34.))
            .px(u(10.))
            .rounded(u(8.))
            .hover(|s| s.bg(c(pal::LINE2)))
            .cursor_pointer()
            .child(div().text_color(c(pal::ACC)).child("▦"))
            .child(div().text_size(u(fs::MD)).font_weight(FontWeight::SEMIBOLD).child(d.source.table.clone()))
            .child(
                div()
                    .text_size(u(fs::SM))
                    .text_color(c(pal::SUB))
                    .child(d.source.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()),
            )
            .when(multi, |e| e.child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child(format!("表 {} つ ▾", d.info.tables.len()))))
            // 窓を開いている間は吹き出しを出さない（窓に重なる）。場所は長いので、ファイルのあるフォルダの名前まで
            .when(!self.tables_open, |e| {
                let folder =
                    d.source.path.parent().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                let file = d.source.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                e.tooltip(tip(if multi {
                    format!("{folder} の {file}\n押すと、このファイルのほかの表に替えられます")
                } else {
                    format!("{folder} の {file}")
                }))
            })
            .on_click(cx.listener(move |me, _, _, cx| {
                if multi {
                    me.tables_open = !me.tables_open;
                    cx.notify();
                }
            }));
        let status = if let Some(b) = busy {
            div().text_color(c(pal::ACC)).child(format!("{b}…"))
        } else if computing {
            div().text_color(c(pal::ACC)).child("数えています…")
        } else {
            // 行の数は期間の帯（「n / 全 行」）だけで言う（同じ数を 2 か所に出さない。v0.11.0）
            div()
                .text_color(c(pal::FAINT))
                .child(format!("{} に読み込み", gb_core::time::format(d.at).split(' ').nth(1).unwrap_or_default()))
        };
        // 読み込み・数え直しの間は、帯の下の端に細い進み具合の線を流す（字だけでは、離れた所から動いていると気づけない）
        let working = busy.is_some() || computing;
        let progress = working.then(|| {
            div().absolute().left_0().right_0().bottom(px(-1.)).h(u(3.)).overflow_hidden().child(
                div().absolute().top_0().h_full().w(gpui::relative(0.28)).rounded(u(2.)).bg(c(pal::ACC)).with_animation(
                    "progress",
                    gpui::Animation::new(std::time::Duration::from_millis(1100)).repeat(),
                    |d, t| d.left(gpui::relative(-0.28 + 1.28 * t)),
                ),
            )
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(10.))
            .h(u(56.))
            .px(u(PAD))
            .bg(c(pal::PANE))
            .border_b_1()
            .border_color(c(pal::LINE))
            .children(progress)
            .child(img(self.icon.clone()).size(u(26.)))
            .child(div().text_size(u(fs::LG)).font_weight(FontWeight::BOLD).child(crate::NAME))
            .child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child(crate::VERSION_LABEL))
            .child(div().w(px(1.)).h(u(22.)).bg(c(pal::LINE)).mx(u(4.)))
            .child(source)
            // 知らせは上の帯の空いた所に出す（図の上に重ねない。v0.10.0 の 8 回目の評価）
            // 知らせが出ている間は、読み込みの時刻（急がない状態）を引っ込めて、知らせに場所を譲る
            .when(note.is_none(), |d| d.child(div().flex_1()).child(div().text_size(u(fs::SM)).child(status)))
            .children(note.map(|n| div().flex_1().min_w_0().flex().justify_center().px(u(8.)).child(Self::note_pill(n))))
            .child(history_buttons(cx, self.narrow))
            // たまにしか使わないファイルの操作は、枠の無い印だけにして、毎日使う物（期間・絞る・パネルを足す）より軽く見せる
            .child(div().w(px(1.)).h(u(22.)).bg(c(pal::LINE)).mx(u(2.)))
            .child(
                btn_icon("reload", Ico::Reload)
                    .tooltip(tip("ファイルを読み直す（F5）。ファイルが書き換わったら自動でも読み直します"))
                    .on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.reload(cx))),
            )
            .child(
                btn_icon("open-other", Ico::Open)
                    .tooltip(tip("ほかのファイルを開く（Ctrl+O）。ファイルを窓へ落としても開けます"))
                    .on_click(|_, _, cx| pick_file(cx)),
            )
            .child(
                btn_primary("add", labeled(Ico::Plus, "パネルを足す", pal::PANE))
                    .tooltip(tip("パネルを足して、右の欄で設定する（Ctrl+N）"))
                    .on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.add_panel(None, cx))),
            )
    }

    fn tables_menu(&self, d: &Data, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let path = d.source.path.clone();
        div()
            .absolute()
            .top(u(52.))
            .left(u(PAD + 180.))
            .w(u(360.))
            .p(u(6.))
            .bg(c(pal::PANE))
            .border_1()
            .border_color(c(pal::LINE))
            .rounded(u(10.))
            .shadow_lg()
            .child(div().px(u(8.)).py(u(4.)).child(heading("このファイルの表")))
            .children(d.info.tables.iter().enumerate().map(|(i, t)| {
                let on = t.name == d.source.table;
                let (p, name) = (path.clone(), t.name.clone());
                div()
                    .id(("table", i))
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .h(u(34.))
                    .px(u(10.))
                    .rounded(u(6.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(c(pal::ACC_SOFT)).text_color(c(pal::ACC)).font_weight(FontWeight::SEMIBOLD))
                    .hover(|s| s.bg(c(pal::ACC_SOFT)))
                    .child(div().flex_1().text_size(u(fs::MD)).child(t.name.clone()))
                    .child(
                        div()
                            .text_size(u(fs::SM))
                            .text_color(c(pal::FAINT))
                            .child(t.rows.map(|r| format!("{} 行", grouped(r as usize))).unwrap_or_else(|| "ビュー".into())),
                    )
                    .on_click(cx.listener(move |me, _, _, cx| {
                        me.tables_open = false;
                        let (p, n) = (p.clone(), name.clone());
                        state(cx).update(cx, |s, cx| s.open_table(p, Some(n), cx));
                    }))
            }))
    }

    fn filterbar(&self, b: &Board, out: Option<&BoardOut>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // 期間は 1 つの欄（Web の画面の「直近 30 日 ▾」と同じ形）。選んでいる期間と日付の範囲を 1 か所で読み、
        // 押すと選べる期間の一覧（帯に札を 5 つ並べない。v0.11.0）
        let when = out.map(|o| match o.range {
            Some((a, z)) => gb_core::time::date_span(a, z - 1),
            None => "全部の行".into(),
        });
        let column = b.time_column.clone().unwrap_or_else(|| "日時の列なし".into());
        let pick = |label: String, p: &Period| {
            let p2 = p.clone();
            Choice::new(label, &b.period == p, move |_, cx| {
                let p = p2.clone();
                state(cx).update(cx, |s, cx| s.set_period(p, cx))
            })
        };
        // 決まった長さ・暦の区切り（今週・先月など）・右に範囲の暦（v0.11.0 の 11 回目の評価: 期間を自由に選べない）
        let calendar = Period::calendar(out.and_then(|o| o.latest));
        let mut choices: Vec<Choice> = vec![Choice::heading("最新の日から")];
        choices.extend(Period::PRESETS.iter().map(|p| pick(p.label(), p)));
        if !calendar.is_empty() {
            choices.push(Choice::heading("暦で"));
            choices.extend(calendar.iter().map(|(name, p)| pick(name.to_string(), p).note(p.label())));
        }
        let cal = self.period_cal.clone();
        let side: widgets::Side = std::rc::Rc::new(move |_, _| {
            div()
                .flex()
                .flex_col()
                .gap(u(6.))
                .child(
                    div()
                        .px(u(4.))
                        .pt(u(2.))
                        .text_size(u(fs::XS))
                        .text_color(c(pal::FAINT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("範囲を選ぶ"),
                )
                .child(gpui_component::calendar::Calendar::new(&cal).first_day_of_week(jiff::civil::Weekday::Monday))
                .child(div().px(u(4.)).text_size(u(fs::XS)).text_color(c(pal::SUB)).child("始めの日と終わりの日を押す"))
                .into_any_element()
        });
        // 暦の区切り（今週・先月）は名前で、自分で選んだ範囲は「範囲」と呼ぶ（日付は横に出る）
        let period_label = if Period::PRESETS.contains(&b.period) {
            b.period.label()
        } else {
            calendar.iter().find(|(_, p)| p == &b.period).map_or("範囲".into(), |(n, _)| n.to_string())
        };
        let periods = widgets::menu_with(
            "period".into(),
            widgets::Trigger::new(
                div()
                    .id("period-btn")
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .h(u(34.))
                    .px(u(12.))
                    .rounded(u(8.))
                    .border_1()
                    .border_color(c(pal::LINE))
                    .bg(c(pal::PANE))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(pal::ACC_LINE)))
                    .child(icon(Ico::Calendar, 15.).text_color(c(pal::ACC)))
                    .child(div().text_size(u(fs::MD)).font_weight(FontWeight::SEMIBOLD).text_color(c(pal::TXT)).child(period_label))
                    .when(!self.narrow, |d| {
                        d.children(when.clone().map(|w| div().text_size(u(fs::MD)).text_color(c(pal::SUB)).nums().child(w)))
                    })
                    .child(icon(Ico::Down, 15.).text_color(c(pal::FAINT))),
            )
            .tip(format!("見る期間を選ぶ（期間は「{column}」の日時で数えます。左の欄の日時の列で替えられます）")),
            choices,
            Some(side),
        );
        let range = out.map(|o| {
            div().text_size(u(fs::SM)).text_color(c(pal::SUB)).nums().child(format!("{} / {} 行", grouped(o.rows), grouped(o.total)))
        });
        let chips = b.slicers.iter().enumerate().map(|(i, f)| {
            chip(
                ("slicer", i),
                div().flex().items_center().gap(u(6.)).child(f.label()).child(icon(Ico::Close, 13.).text_color(c(pal::PICK_INK))),
                Tone::Pick,
            )
            .cursor_pointer()
            .hover(|s| s.border_color(c(pal::PICK)))
            .tooltip(tip("この絞り込みを外す"))
            .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.remove_slicer(i, cx)))
        });
        let problems = out.map(|o| o.problems.clone()).unwrap_or_default();
        let dragging_column = self.col_live.is_some();
        div()
            .id("filterbar")
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(u(12.))
            .min_h(u(50.))
            // 列を落とすと、その列で絞る窓が開く
            .drag_over::<grid::ColumnDrag>(|st, _, _, _| st.bg(alpha(pal::PICK, 0.12)))
            .on_drop(cx.listener(|me, d: &grid::ColumnDrag, window, cx| {
                me.open_picker_at(Some(d.name.to_string()), Some(window.mouse_position()), cx)
            }))
            .px(u(PAD))
            .py(u(8.))
            .bg(c(pal::PANE))
            .border_b_1()
            .border_color(c(pal::LINE))
            .child(if b.time_column.is_some() { periods.into_any_element() } else { div().into_any_element() })
            .children(range)
            .child(div().w(px(1.)).h(u(22.)).bg(c(pal::LINE)))
            .children(chips)
            .child(
                btn("add-filter", labeled(Ico::Filter, "絞る", pal::SUB))
                    // 窓を開いている間は吹き出しを出さない（窓の見出しに重なる）
                    .when(self.picker.is_none(), |d| {
                        d.tooltip(tip("どの列でも、値や範囲でボード全体を絞る（Ctrl+F）。横棒や表の値を押しても絞れます"))
                    })
                    .on_click(cx.listener(|me, e: &ClickEvent, _, cx| me.open_picker_at(None, Some(e.position()), cx))),
            )
            // 補足はいつも出さない（どの帯にも灰色の言葉があると、どれも同じ強さに見える）。列を引いている間だけ
            .when(dragging_column, |d| {
                d.child(div().text_size(u(fs::SM)).text_color(c(pal::PICK_INK)).child("ここへ落とすと、その列で絞れます"))
            })
            .when(b.slicers.len() > 1, |d| {
                d.child(
                    btn_quiet("clear", "全部外す")
                        .text_size(u(fs::SM))
                        .on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.clear_slicers(cx))),
                )
            })
            .children(problems.into_iter().enumerate().map(|(i, p)| chip(("problem", i), p, Tone::Bad)))
            .child(div().flex_1())
            .child(self.page_tabs(b, cx))
    }

    fn column_row(&self, i: usize, s: &ColumnStat, b: &Board, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        {
            let name = s.name.clone();
            let is_axis = b.time_column.as_deref() == Some(s.name.as_str());
            let add_name = s.name.clone();
            let filter_name = s.name.clone();
            let open = self.col_open == Some(i);
            // 期間を数える日時の列は、名前の横の小さな札で（行の下に札を並べると、列の一覧が縦に長くなる。v0.11.0）。
            // ほかの日時の列を基準にするのは、行を押して出る操作から
            let axis = is_axis.then(|| {
                div()
                    .id(("axis", i))
                    .flex_none()
                    .px(u(6.))
                    .rounded_full()
                    .bg(c(pal::OK_SOFT))
                    .text_size(u(fs::XS))
                    .text_color(c(pal::OK))
                    .child("基準")
                    .tooltip(tip("期間と推移は、この列の日時で数えます"))
            });
            let make_axis = (s.kind == Kind::Time && !is_axis).then(|| {
                let n = name.clone();
                btn(("col-axis", i), labeled(Ico::Calendar, "基準の日時にする", pal::SUB))
                    .text_size(u(fs::SM))
                    .tooltip(tip("期間と推移を、この列の日時で数える"))
                    .on_click(cx.listener(move |me, _, _, cx| {
                        me.col_open = None;
                        let n = n.clone();
                        state(cx).update(cx, |s, cx| s.edit(cx, |b| b.time_column = Some(n)))
                    }))
            });
            div()
                .id(("col", i))
                .group("col")
                .relative()
                .flex()
                .items_center()
                .gap(u(8.))
                .min_h(u(44.))
                .pl(u(8.))
                .pr(u(24.))
                .py(u(4.))
                .rounded(u(8.))
                .when(!open, |d| d.hover(|s| s.bg(c(pal::SURFACE))))
                // 引いて升の空いた所へ（パネルを作る）・パネルの受け口へ（組み直す）
                .cursor_grab()
                .on_drag(grid::ColumnDrag { name: s.name.clone().into() }, |d: &grid::ColumnDrag, at, _, cx| {
                    cx.new(|_| panel::Ghost::Label(d.name.clone(), at))
                })
                // 押すと、その行の下に「パネルにする・絞る」を出す（押して何も起きない行にしない）。2 度押すとパネルを足す
                .on_click({
                    let n = s.name.clone();
                    cx.listener(move |me, e: &ClickEvent, _, cx| {
                        if e.click_count() >= 2 {
                            me.col_open = None;
                            let n = n.clone();
                            state(cx).update(cx, |s, cx| s.add_panel(Some(&n), cx))
                        } else {
                            me.col_open = if me.col_open == Some(i) { None } else { Some(i) };
                        }
                        cx.notify();
                    })
                })
                .when(open, |d| d.bg(c(pal::ACC_SOFT)))
                .child(kind_mark(s.kind))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(u(6.))
                                .min_w_0()
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_size(u(fs::MD))
                                        .font_weight(FontWeight::MEDIUM)
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(s.name.clone()),
                                )
                                .children(axis),
                        )
                        .child(
                            div()
                                .text_size(u(fs::XS))
                                .text_color(c(pal::FAINT))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(column_note(s)),
                        )
                        .children(open.then(|| {
                            let add = s.name.clone();
                            let filter = s.name.clone();
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(u(6.))
                                .pt(u(6.))
                                .pb(u(2.))
                                .child(
                                    btn(("col-add", i), labeled(Ico::Plus, "パネルにする", pal::ACC))
                                        .text_size(u(fs::SM))
                                        .tooltip(tip(add_words(s)))
                                        .on_click(cx.listener(move |me, _, _, cx| {
                                            me.col_open = None;
                                            let n = add.clone();
                                            state(cx).update(cx, |s, cx| s.add_panel(Some(&n), cx))
                                        })),
                                )
                                .child(
                                    btn(("col-filter", i), labeled(Ico::Filter, "絞る", pal::SUB))
                                        .text_size(u(fs::SM))
                                        .tooltip(tip(format!("「{}」の値や範囲でボードを絞る", s.name)))
                                        .on_click(cx.listener(move |me, e: &ClickEvent, _, cx| {
                                            me.col_open = None;
                                            me.open_picker_at(Some(filter.clone()), Some(e.position()), cx)
                                        })),
                                )
                                .children(make_axis)
                                .child(
                                    div()
                                        .w_full()
                                        .text_size(u(fs::XS))
                                        .text_color(c(pal::FAINT))
                                        .child("ボードへ引くと好きな所に作れ、パネルへ落とすと組み直せます"),
                                )
                        })),
                )
                // 引ける事を、指を乗せる前から薄い印で見せる（乗せると、絞る・足すの印に替わる）
                .when(!open, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .right(u(8.))
                            .flex()
                            .items_center()
                            .opacity(0.35)
                            .group_hover("col", |s| s.opacity(0.))
                            .child(icon(Ico::Grip, 14.).text_color(c(pal::FAINT))),
                    )
                })
                // 絞る・足すの印は、指を乗せた行だけに重ねて出す（12 列で 24 個並ぶと列の名前より目を引き、
                // 日時の範囲などの言葉を切っていた。行は引けば作れ、押せる事は吹き出しで分かる）
                .when(!open, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .right(u(4.))
                            .flex()
                            .items_center()
                            .pl(u(6.))
                            .bg(c(pal::SURFACE))
                            .opacity(0.)
                            .group_hover("col", |s| s.opacity(1.))
                            .child(
                                btn_icon(("filter-col", i), Ico::Filter)
                                    .tooltip(tip(format!("「{}」の値や範囲でボードを絞る", s.name)))
                                    .on_click(cx.listener(move |me, e: &ClickEvent, _, cx| {
                                        me.open_picker_at(Some(filter_name.clone()), Some(e.position()), cx)
                                    })),
                            )
                            .child(btn_icon(("add-col", i), Ico::Plus).tooltip(tip(add_words(s))).on_click(move |_, _, cx| {
                                let n = add_name.clone();
                                state(cx).update(cx, |s, cx| s.add_panel(Some(&n), cx))
                            })),
                    )
                })
        }
    }

    /// つないだ表の札（何をどうつないだか・外す・合わなかった行の知らせ）。
    fn link_rows(&self, d: &Data, b: &Board) -> impl IntoElement + use<> {
        let rows = b.links.iter().enumerate().map(|(i, l)| {
            let note = d.link_notes.get(i).cloned().flatten();
            div()
                .flex()
                .flex_col()
                .px(u(8.))
                .py(u(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(u(6.))
                        .child(
                            div()
                                .text_size(u(fs::MD))
                                .text_color(c(pal::ACC))
                                .child(if matches!(l, gb_core::combine::Link::Append { .. }) { "⇣" } else { "⇢" }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(u(fs::MD))
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(l.name_from(&d.source.path)),
                                )
                                .child(div().text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(l.how())),
                        )
                        .child(
                            btn_icon(("unlink", i), Ico::Close)
                                .text_size(u(fs::XS))
                                .tooltip(tip("このつなぎを外す（足した列・行が消えます）"))
                                .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.remove_link(i, cx))),
                        ),
                )
                .children(note.map(|n| div().pl(u(20.)).text_size(u(fs::XS)).text_color(c(pal::PICK_INK)).child(n)))
        });
        div().flex().flex_col().px(u(8.)).pb(u(8.)).mb(u(4.)).border_b_1().border_color(c(pal::LINE2)).children(rows)
    }

    fn side_w(&self) -> f32 {
        if self.side_now {
            SIDE_W
        } else if self.side_open {
            SIDE_NAMED
        } else {
            SIDE_RAIL
        }
    }

    /// 畳んだ左の欄: 開く印と、列の印だけ（名前は指を乗せると出る。引いて作る・組み直すのは開いているときと同じ）。
    /// 自動で細くしたとき（開いていたのを、組む欄のために細くした）は、印の横に名前も出す。
    fn side_rail(&self, d: &Data, cx: &mut Context<Self>) -> gpui::AnyElement {
        let named = self.side_open;
        let marks = d.stats.iter().enumerate().map(|(i, s)| {
            div()
                .id(("rail-col", i))
                .flex()
                .items_center()
                .gap(u(6.))
                .when(named, |d| d.w_full().px(u(6.)).h(u(32.)))
                .when(!named, |d| d.justify_center().size(u(32.)))
                .rounded(u(8.))
                .hover(|st| st.bg(c(pal::SURFACE)))
                .cursor_grab()
                .tooltip(tip(format!("{}（{}）\n右へ引くと、作る・組み直す・絞る", s.name, column_note(s))))
                .on_drag(grid::ColumnDrag { name: s.name.clone().into() }, |d: &grid::ColumnDrag, at, _, cx| {
                    cx.new(|_| panel::Ghost::Label(d.name.clone(), at))
                })
                .child(kind_mark(s.kind))
                .when(named, |d| {
                    d.child(
                        div().min_w_0().text_size(u(fs::SM)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(s.name.clone()),
                    )
                })
        });
        div()
            .id("rail")
            .flex()
            .flex_col()
            .items_center()
            .gap(u(2.))
            .when(named, |d| d.px(u(6.)))
            .w(u(self.side_w()))
            .flex_none()
            .h_full()
            .pt(u(10.))
            .bg(c(pal::PANE))
            .border_r_1()
            .border_color(c(pal::LINE))
            .child(btn_icon("side-open", Ico::SideOpen).mb(u(6.)).tooltip(tip("データの列を開く")).on_click(cx.listener(|me, _, _, cx| {
                me.side_open = true;
                me.side_kept = true;
                cx.notify();
            })))
            .child(
                div()
                    .id("rail-cols")
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(u(2.))
                    .when(named, |d| d.w_full())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(marks),
            )
            .into_any_element()
    }

    fn sidebar(&self, d: &Data, b: &Board, cx: &mut Context<Self>) -> gpui::AnyElement {
        if !self.side_now {
            return self.side_rail(d, cx);
        }
        // 列を、どの表から来たかでまとめる（つないでいなければ、見出しなしの 1 まとまり）
        let grouped_cols = d.groups.len() > 1;
        let mut items: Vec<gpui::AnyElement> = vec![];
        for (gi, g) in d.groups.iter().enumerate() {
            if grouped_cols {
                items.push(
                    div()
                        .id(("group", gi))
                        .px(u(8.))
                        .pt(u(if gi == 0 { 4. } else { 14. }))
                        .pb(u(2.))
                        .child(heading(g.label.clone()))
                        .into_any_element(),
                );
            }
            for name in &g.columns {
                if let Some((i, st)) = d.stats.iter().enumerate().find(|(_, st)| &st.name == name) {
                    items.push(self.column_row(i, st, b, cx).into_any_element());
                }
            }
        }
        let links = (!b.links.is_empty()).then(|| self.link_rows(d, b));
        div()
            .flex()
            .flex_col()
            .w(u(SIDE_W))
            .flex_none()
            .h_full()
            .bg(c(pal::PANE))
            .border_r_1()
            .border_color(c(pal::LINE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .pl(u(16.))
                    .pr(u(8.))
                    .pt(u(12.))
                    .pb(u(6.))
                    .child(
                        div()
                            .id("side-head")
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .items_baseline()
                            .gap(u(8.))
                            .tooltip(tip("列を右へ引くと、パネルを作る・組み直す・絞る"))
                            .child(heading("データの列"))
                            .child(
                                div()
                                    .min_w_0()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .text_size(u(fs::XS))
                                    .text_color(c(pal::FAINT))
                                    .child(format!("{} 列", d.stats.len())),
                            ),
                    )
                    .child(
                        btn_quiet("link", labeled(Ico::Link, "つなぐ", pal::FAINT))
                            .flex_none()
                            .text_size(u(fs::SM))
                            .tooltip(tip("ほかの表やファイルを組み合わせて、同じボードで見る"))
                            .on_click(cx.listener(|me, e: &ClickEvent, _, cx| me.open_linker(Some(e.position()), cx))),
                    )
                    .child(btn_icon("side-close", Ico::SideClose).tooltip(tip("データの列を畳む（升を広く使う）")).on_click(cx.listener(
                        |me, _, _, cx| {
                            me.side_open = false;
                            cx.notify();
                        },
                    ))),
            )
            // 列で何ができるかを、見出しのすぐ下に 1 行で（押す・引く。見つけてもらえない操作を作らない）
            .child(div().px(u(16.)).pb(u(6.)).text_size(u(fs::XS)).text_color(c(pal::FAINT)).child("押して選ぶ · 右へ引いて好きな所に置く"))
            .children(links)
            .child(div().id("columns").flex_1().min_h_0().overflow_y_scroll().px(u(8.)).children(items))
            .children(
                d.table
                    .notes
                    .iter()
                    .take(3)
                    .map(|n| div().px(u(16.)).py(u(4.)).text_size(u(fs::XS)).text_color(c(pal::PICK_INK)).child(n.clone())),
            )
            .child(
                div().p(u(12.)).border_t_1().border_color(c(pal::LINE)).child(
                    btn_quiet("reset", "↺ ボードを最初の形に戻す")
                        .w_full()
                        .text_size(u(fs::SM))
                        .tooltip(tip("表の形から組み直す（今のパネルは消えます）"))
                        .on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.reset_board(cx))),
                ),
            )
            .into_any_element()
    }

    /// 上の帯の中の知らせ。現れるときだけ色を濃くして目を引き、すぐ落ち着いた色に戻す（読む間は邪魔をしない）。
    fn note_pill(n: Note) -> impl IntoElement {
        let (soft, line, ink) = if n.bad {
            (pal::BAD_SOFT, pal::BAD_LINE, pal::BAD)
        } else if n.warn {
            (pal::PICK_SOFT, pal::PICK_LINE, pal::PICK_INK)
        } else {
            (pal::ACC_SOFT, pal::ACC_LINE, pal::ACC)
        };
        let full = n.text.clone();
        let key = gpui::SharedString::from(format!("note-{:?}", n.at));
        div()
            .id(key.clone())
            .flex()
            .items_center()
            .gap(u(10.))
            .min_w_0()
            .max_w(u(760.))
            .min_h(u(34.))
            .max_h(u(46.))
            .py(u(3.))
            .pl(u(12.))
            .pr(u(8.))
            .rounded(u(8.))
            .border_1()
            .border_color(c(line))
            .bg(c(soft))
            .text_size(u(fs::MD))
            .tooltip(tip(full))
            .child(icon(if n.bad || n.warn { Ico::Warn } else { Ico::Check }, 14.).text_color(c(ink)))
            // 狭い窓でも読めるよう 2 行まで折り返す（全文は吹き出しにも）
            .child(div().min_w_0().overflow_hidden().line_clamp(2).line_height(u(18.)).child(n.text.clone()))
            .when_some(n.act, |d, act| {
                d.child(
                    div()
                        .id("note-act")
                        .flex_none()
                        .px(u(8.))
                        .py(u(3.))
                        .rounded(u(6.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(ink))
                        .hover(|s| s.bg(c(pal::PANE)))
                        .cursor_pointer()
                        .child(act.label())
                        .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.note_act(act, cx))),
                )
            })
            .child(
                div()
                    .id("note-x")
                    .flex_none()
                    .p(u(4.))
                    .rounded(u(6.))
                    .hover(|s| s.bg(c(pal::PANE)))
                    .cursor_pointer()
                    .child(icon(Ico::Close, 12.).text_color(c(pal::FAINT)))
                    .on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.dismiss_note(cx))),
            )
            .with_animation(key, gpui::Animation::new(std::time::Duration::from_millis(900)), move |d, t| {
                // 初めは濃い色、だんだん落ち着いた色へ
                let k = (1.0 - t).powi(2);
                d.bg(gpui::Rgba::from(c(soft)).blend(gpui::Rgba { a: 0.45 * k, ..gpui::Rgba::from(c(line)) }))
            })
    }

    fn note(&self, n: Option<Note>) -> Option<impl IntoElement + use<>> {
        let n = n?;
        Some(
            div().absolute().bottom(u(24.)).left_0().right_0().flex().justify_center().child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(14.))
                    .px(u(16.))
                    .py(u(10.))
                    .rounded(u(10.))
                    .bg(if n.bad { c(pal::BAD) } else { c(pal::TXT) })
                    .text_color(c(pal::PANE))
                    .text_size(u(fs::MD))
                    .shadow_lg()
                    .child(n.text.clone())
                    .when_some(n.act, |d, act| {
                        d.child(
                            div()
                                .id("note-act")
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(pal::PICK))
                                .cursor_pointer()
                                .child(act.label())
                                .on_click(move |_, _, cx| state(cx).update(cx, |s, cx| s.note_act(act, cx))),
                        )
                    })
                    .child(
                        div()
                            .id("note-x")
                            .cursor_pointer()
                            .child(icon(Ico::Close, 14.).text_color(alpha(0xffffff, 0.75)))
                            .on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.dismiss_note(cx))),
                    ),
            ),
        )
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (data, board, out, editing, computing, busy, note) = {
            let s = state(cx).read(cx);
            (s.data.clone(), s.board.clone(), s.out.clone(), s.editing, s.computing, s.busy.clone(), s.note.clone())
        };
        // 暦は、今見ている範囲を印にして開く（ほかで期間を替えたら、暦もそれに合わせる）
        let day = |ms: i64| gb_core::time::to_naive(ms).format("%Y-%m-%d").to_string().parse::<jiff::civil::Date>().ok();
        let want = match out.as_ref().and_then(|o| o.range) {
            Some((a, z)) => gpui_component::calendar::Date::Range(day(a), day(z - 1)),
            None => gpui_component::calendar::Date::Range(None, None),
        };
        // 始めの日だけ押した途中（終わりの日を待っている）は、そのままにする
        let now = self.period_cal.read(cx).date();
        if now != want && !matches!(now, gpui_component::calendar::Date::Range(Some(_), None)) {
            self.period_cal.update(cx, |c, cx| c.set_date(want, window, cx));
        }
        let root = div()
            .id("main")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(pal::BG))
            .text_color(c(pal::TXT))
            .font_family(crate::theme::ui_font())
            .on_action(|_: &OpenFile, _, cx| pick_file(cx))
            .on_action(|_: &Reload, _, cx| state(cx).update(cx, |s, cx| s.reload(cx)))
            .on_action(|_: &AddPanel, _, cx| state(cx).update(cx, |s, cx| s.add_panel(None, cx)))
            .on_action(cx.listener(|me, _: &AddFilter, _, cx| me.open_picker(None, cx)))
            .on_action(cx.listener(|_, _: &MoveLeft, _, cx| nudge(cx, (-1, 0, 0, 0))))
            .on_action(cx.listener(|_, _: &MoveRight, _, cx| nudge(cx, (1, 0, 0, 0))))
            .on_action(cx.listener(|_, _: &MoveUp, _, cx| nudge(cx, (0, -1, 0, 0))))
            .on_action(cx.listener(|_, _: &MoveDown, _, cx| nudge(cx, (0, 1, 0, 0))))
            .on_action(cx.listener(|_, _: &Wider, _, cx| nudge(cx, (0, 0, 1, 0))))
            .on_action(cx.listener(|_, _: &Narrower, _, cx| nudge(cx, (0, 0, -1, 0))))
            .on_action(cx.listener(|_, _: &Taller, _, cx| nudge(cx, (0, 0, 0, 1))))
            .on_action(cx.listener(|_, _: &Shorter, _, cx| nudge(cx, (0, 0, 0, -1))))
            .on_action(|_: &PrevPage, _, cx| state(cx).update(cx, |s, cx| s.step_page(-1, cx)))
            .on_action(|_: &NextPage, _, cx| state(cx).update(cx, |s, cx| s.step_page(1, cx)))
            .on_action(|_: &Undo, _, cx| state(cx).update(cx, |s, cx| s.undo(cx)))
            .on_action(|_: &Redo, _, cx| state(cx).update(cx, |s, cx| s.redo(cx)))
            .on_action(cx.listener(|me, _: &CloseTop, _, cx| {
                if me.page_menu.is_some() {
                    me.page_menu = None;
                    cx.notify();
                } else if me.linker.is_some() {
                    me.linker = None;
                    cx.notify();
                } else if me.picker.is_some() {
                    me.picker = None;
                    cx.notify();
                } else if me.tables_open {
                    me.tables_open = false;
                    cx.notify();
                } else {
                    state(cx).update(cx, |s, cx| s.set_editing(None, cx));
                }
            }))
            .on_drop(|paths: &ExternalPaths, _, cx| open_dropped(paths, cx))
            .drag_over::<ExternalPaths>(|st, _, _, _| st.bg(c(pal::DROP)));

        let (Some(d), Some(b)) = (data, board) else {
            let note = self.note(note).map(|n| n.into_any_element());
            return root.child(welcome::welcome(self.icon.clone(), cx)).children(note);
        };
        let editing = editing.filter(|id| b.panel(*id).is_some());
        let stale = computing && out.is_some();
        // 組む欄の見出しを、組んでいるパネルに合わせる
        if editing != self.title_for {
            self.title_for = editing;
            let v = editing.and_then(|id| b.panel(id)).map(|p| p.title.clone()).unwrap_or_default();
            self.title.update(cx, |i, cx| i.set_value(v, window, cx));
        }
        let topbar = self.topbar(busy.as_deref(), computing, &d, note, cx);
        let ed = editing.and_then(|id| b.panel(id)).map(|p| editor::editor(p, &d, &b, &self.title));
        let menu = self.tables_open.then(|| self.tables_menu(&d, cx));
        if std::mem::take(&mut self.pending_clear) {
            for i in [&self.find, &self.lo, &self.hi] {
                i.update(cx, |i, cx| i.set_value("", window, cx));
            }
        }
        if std::mem::take(&mut self.pending_focus) && self.picker.is_some() {
            let ranged =
                self.picker.as_ref().and_then(|p| p.column.as_deref()).and_then(|n| d.stat(n)).is_some_and(|s| !picker::by_values(s));
            let field = if ranged { &self.lo } else { &self.find };
            field.update(cx, |i, cx| i.focus(window, cx));
        }
        if std::mem::take(&mut self.pending_page)
            && let Some(page) = self.page_menu.as_ref().map(|m| m.page)
        {
            let name = b.page_name(page);
            self.page_title.update(cx, |i, cx| {
                i.set_value(name, window, cx);
                i.focus(window, cx);
            });
        }
        let picker = self.picker_view(&d, &b, cx);
        let page_menu = self.page_menu_view(&b, cx);
        let linker = self.linker_view(&d, &b, cx);
        self.update_fit(&b, cx);
        self.narrow = f32::from(window.viewport_size().width) < 1500.0;
        let filterbar = self.filterbar(&b, out.as_deref(), cx);
        // 狭い窓（論理 1500px 未満）で組む欄を開いている間は、左の欄を畳む（升が 4 列のまま押し縮められ、中身が読めなくなる）
        if ed.is_none() {
            self.side_kept = false;
        }
        self.side_now = self.side_open && (self.side_kept || !(ed.is_some() && f32::from(window.viewport_size().width) < 1500.0));
        let sidebar = self.sidebar(&d, &b, cx);
        // 升の幅（px）: 窓の幅から左の欄・組む欄・余白を引いた物。パネルが狭いときの出し分けに使う
        let canvas_w = f32::from(window.viewport_size().width)
            - self.side_w()
            - if ed.is_some() { editor::WIDTH } else { 0.0 }
            - PAD
            - (PAD - panel::GAP);
        let grid = self.grid(&b, out.as_ref(), editing, stale, canvas_w, cx);
        root.child(topbar)
            .child(filterbar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(sidebar)
                    .child(div().flex().flex_col().flex_1().min_w_0().h_full().child(grid))
                    .children(ed),
            )
            .children(menu)
            .children(picker)
            .children(page_menu)
            .children(linker)
    }
}
