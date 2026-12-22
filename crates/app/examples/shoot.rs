//! 画面の撮影（窓を出さずに描いて PNG にする。見直し・見比べに使う）。
//!
//!     cargo run -p glanceboard --example shoot -- <出力フォルダ> [--scenes splash,welcome,board] [--sizes 1728x1152,1536x864,1280x720]
//!
//! 大きさは 2160×1440・表示倍率 125% の PC と同じ（1728×1152 の論理 px を 1.25 倍で描く）。
//! 見本のデータは作り物（gb_core::sample）。場面ごとに新しい覚えの置き場で撮る。

use gb_core::layout::Rect;
use gb_ui::state::{install, state};
use gb_ui::views::splash::Splash;
use gpui::{AppContext, HeadlessAppContext, Window, px, size};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn parse_size(s: &str) -> Option<(f32, f32)> {
    let (w, h) = s.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

fn pump(cx: &mut HeadlessAppContext, limit: Duration, cond: &dyn Fn(&mut HeadlessAppContext) -> bool) -> bool {
    let end = Instant::now() + limit;
    loop {
        cx.run_until_parked();
        if cond(cx) {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        cx.advance_clock(Duration::from_millis(50));
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// 場面: 名前・見本を開くか・開いた後に動かす物。
type Scene = (&'static str, bool, Option<fn(&mut Window, &mut gpui::App)>);

fn first_panel(cx: &gpui::App, view: gb_core::board::View) -> Option<u64> {
    state(cx).read(cx).board.as_ref()?.panels.iter().find(|p| p.view == view).map(|p| p.id)
}

fn open_filter(window: &mut Window, cx: &mut gpui::App, column: Option<&str>) {
    let v = gb_ui::main_view(window, cx).expect("本体がありません");
    v.update(cx, |me, cx| me.open_picker(column.map(str::to_string), cx));
}

/// 見本のファイルの、ほかの表（設備マスタ・合金別の目標）。
fn other(cx: &gpui::App, table: &str) -> gb_core::board::SourceRef {
    let path = state(cx).read(cx).data.as_ref().expect("データがありません").source.path.clone();
    gb_core::board::SourceRef { path, table: table.into() }
}

fn master(cx: &gpui::App) -> gb_core::board::SourceRef {
    other(cx, "設備マスタ")
}

fn linker(window: &mut Window, cx: &mut gpui::App, pick: Option<&str>) {
    let v = gb_ui::main_view(window, cx).expect("本体がありません");
    let s = pick.map(|t| other(cx, t));
    v.update(cx, |me, cx| {
        me.open_linker(None, cx);
        if let Some(s) = s {
            me.pick_table(s, cx);
        }
    });
}

/// ページを 2 つにする（「概要」と「品質」。品質には横棒と推移を移して、品質を見ている所）。
fn two_pages(cx: &mut gpui::App) {
    state(cx).update(cx, |s, cx| {
        s.rename_page(0, "概要", cx);
        s.add_page(cx);
        s.rename_page(1, "品質", cx);
        let ids: Vec<u64> = s
            .board
            .as_ref()
            .map(|b| b.panels.iter().filter(|p| p.view != gb_core::board::View::Kpi).take(2).map(|p| p.id).collect())
            .unwrap_or_default();
        for id in ids {
            s.move_panel_to_page(id, 1, cx);
        }
    });
}

/// 条件に合う最初のパネルを変える（変えたパネルの番号）。
fn change(cx: &mut gpui::App, pick: impl Fn(&gb_core::board::Panel) -> bool, f: impl FnOnce(&mut gb_core::board::Panel)) -> Option<u64> {
    let id = state(cx).read(cx).board.as_ref()?.panels.iter().find(|p| pick(p))?.id;
    state(cx).update(cx, |s, cx| s.update_panel(id, cx, f));
    Some(id)
}

/// 色分け: 設備ごとの横棒を合金で、件数の推移を設備で、重量の推移を工程で分ける。
fn split(cx: &mut gpui::App) {
    use gb_core::board::View;
    change(cx, |p| p.view == View::Bar && p.group.as_deref() == Some("設備"), |p| p.split = Some("合金".into()));
    change(cx, |p| p.view == View::Column, |p| p.split = Some("設備".into()));
    change(cx, |p| p.view == View::Line, |p| p.split = Some("工程".into()));
}

/// ガントチャート: 重量の推移を、設備ごとのガントチャート（合金で色分け）にする。scale は目盛り（None は自動）。
fn gantt(cx: &mut gpui::App, scale: Option<gb_core::time::Bucket>, edit: bool) -> Option<u64> {
    use gb_core::board::View;
    let d = state(cx).read(cx).data.clone()?;
    let time = state(cx).read(cx).board.as_ref().and_then(|b| b.time_column.clone());
    let id = change(
        cx,
        |p| p.view == View::Line,
        |p| {
            gb_ui::views::editor::gantt_defaults(p, &d, time.as_deref());
            p.view = View::Gantt;
            p.split = Some("合金".into());
            p.bucket = scale;
        },
    );
    if let Some(id) = id
        && let Some(r) = state(cx).read(cx).board.as_ref().and_then(|b| b.panel(id)).and_then(|p| p.at)
    {
        state(cx).update(cx, |s, cx| {
            s.place_panel(id, gb_core::layout::Rect { x: 0, w: 24, h: 13, ..r }, cx);
            if edit {
                s.set_editing(Some(id), cx);
            }
        });
    }
    id
}

/// 時刻の目盛りのガントを、古い側へ 2 日ほど送った所（左右へ送る帯と「最新へ」が出る）。
fn gantt_back(cx: &mut gpui::App) {
    let id = gantt(cx, Some(gb_core::time::Bucket::Hour), false);
    let latest = state(cx).read(cx).data.as_ref().and_then(|d| d.stat("開始日時")).and_then(|s| s.max).map(|m| m as i64);
    if let (Some(id), Some(t)) = (id, latest) {
        let end = Some(t - 2 * gb_core::time::DAY);
        state(cx).update(cx, |s, cx| s.set_pan(id, gb_ui::state::Pan { end, rest: 0.0 }, cx));
    }
}

/// クロス集計: 設備ごとでない方の横棒を 設備 × 合金 の表にして、組む欄を開く。
fn cross(cx: &mut gpui::App) {
    use gb_core::board::View;
    let id = change(
        cx,
        |p| p.view == View::Bar && p.group.as_deref() != Some("設備"),
        |p| {
            p.view = View::Cross;
            (p.group, p.split) = (Some("設備".into()), Some("合金".into()));
        },
    );
    if let Some(id) = id
        && let Some(r) = state(cx).read(cx).board.as_ref().and_then(|b| b.panel(id)).and_then(|p| p.at)
    {
        state(cx).update(cx, |s, cx| {
            s.place_panel(id, gb_core::layout::Rect { w: 16, h: 12, ..r }, cx);
            s.set_editing(Some(id), cx);
        });
    }
}

/// 散布図: 工程ごとの横棒を 板厚 × 重量（合金で色分け）にして、組む欄を開く。
fn scatter(cx: &mut gpui::App, edit: bool) {
    use gb_core::board::View;
    let id = change(
        cx,
        |p| p.view == View::Bar && p.group.as_deref() == Some("工程"),
        |p| {
            p.view = View::Scatter;
            (p.x, p.measure.column, p.split) = (Some("板厚mm".into()), Some("重量kg".into()), Some("合金".into()));
        },
    );
    if let Some(id) = id
        && let Some(r) = state(cx).read(cx).board.as_ref().and_then(|b| b.panel(id)).and_then(|p| p.at)
    {
        state(cx).update(cx, |s, cx| {
            s.place_panel(id, gb_core::layout::Rect { w: 16, h: 12, ..r }, cx);
            if edit {
                s.set_editing(Some(id), cx);
            }
        });
    }
}

/// スライサー: 設備ごとの横棒を 設備 のスライサーにして、2 つ選ぶ（散布図などほかのパネルが絞られる）。
fn slicer(cx: &mut gpui::App) {
    use gb_core::board::View;
    scatter(cx, false);
    let id = change(cx, |p| p.view == View::Bar && p.group.as_deref() == Some("設備"), |p| p.view = View::Slicer);
    if let Some(id) = id
        && let Some(r) = state(cx).read(cx).board.as_ref().and_then(|b| b.panel(id)).and_then(|p| p.at)
    {
        state(cx).update(cx, |s, cx| {
            s.place_panel(id, gb_core::layout::Rect { h: 10, ..r }, cx);
            s.toggle_value("設備", "CR1", cx);
            s.toggle_value("設備", "CR2", cx);
        });
    }
}

/// 左の欄の列（logical px の所）を押して、to まで引いた途中（離さない）。
fn drag_from_sidebar(window: &mut gpui::Window, cx: &mut gpui::App, from: (f32, f32), to: (f32, f32)) {
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, PlatformInput, point};
    let at = |x: f32, y: f32| point(px(x), px(y));
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: at(from.0, from.1),
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    for k in 1..=12 {
        let f = k as f32 / 12.0;
        window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: at(from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f),
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }),
            cx,
        );
    }
}

/// その所を 1 度押す（押して離す）。
fn click_at(window: &mut gpui::Window, cx: &mut gpui::App, at: (f32, f32)) {
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point};
    let position = point(px(at.0), px(at.1));
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, modifiers: Modifiers::default(), click_count: 1 }),
        cx,
    );
}

/// 左の欄の「合金」の行（1728×1152 の見本のボード）。
const ALLOY_ROW: (f32, f32) = (86.0, 427.0);
/// 左の欄の「良品」の行。
const GOOD_ROW: (f32, f32) = (86.0, 710.0);

/// 複合グラフ: 件数の推移を、合金で積み上げた棒と良品の割合の線（右の目盛り）にして、幅いっぱいに広げる。
fn combo(cx: &mut gpui::App, edit: bool) {
    use gb_core::board::{Layer, View};
    use gb_core::query::{Agg, Measure};
    let id = change(
        cx,
        |p| p.view == View::Column,
        |p| {
            p.view = View::Combo;
            p.split = Some("合金".into());
            p.layers = vec![Layer::new(Measure::of(Agg::Mean, "良品"))];
        },
    );
    widen(cx, id, edit);
}

/// 分布: 合金ごとの横棒を、板厚mm の分布にして組む欄を開く。
fn hist(cx: &mut gpui::App) {
    use gb_core::board::View;
    use gb_core::query::Measure;
    let id = change(
        cx,
        |p| p.view == View::Bar && p.group.as_deref() == Some("合金"),
        |p| {
            p.view = View::Hist;
            (p.group, p.split, p.x, p.measure) = (None, None, Some("板厚mm".into()), Measure::count());
        },
    );
    if let Some(id) = id {
        state(cx).update(cx, |s, cx| s.set_editing(Some(id), cx));
    }
}

/// パレート図: 設備ごとの横棒を、不良区分ごとの件数（「なし」を除く）の棒と、件数の累積比率の線にする。
fn pareto(cx: &mut gpui::App) {
    use gb_core::board::{Accum, Layer, View};
    use gb_core::query::{Cond, Filter, Measure};
    let id = change(
        cx,
        |p| p.view == View::Bar && p.group.as_deref() == Some("設備"),
        |p| {
            p.view = View::Combo;
            (p.group, p.split) = (Some("不良区分".into()), None);
            p.filters = vec![Filter { column: "不良区分".into(), cond: Cond::NotIn { values: vec!["なし".into()] } }];
            p.layers = vec![Layer { accum: Accum::Share, ..Layer::new(Measure::count()) }];
        },
    );
    widen(cx, id, false);
}

/// パネルを幅いっぱい・13 段にする（組む欄を開くなら開く）。
fn widen(cx: &mut gpui::App, id: Option<u64>, edit: bool) {
    if let Some(id) = id
        && let Some(r) = state(cx).read(cx).board.as_ref().and_then(|b| b.panel(id)).and_then(|p| p.at)
    {
        state(cx).update(cx, |s, cx| {
            s.place_panel(id, gb_core::layout::Rect { x: 0, w: 24, h: 11, ..r }, cx);
            if edit {
                s.set_editing(Some(id), cx);
            }
        });
    }
}

fn scenes() -> Vec<Scene> {
    vec![
        ("splash", false, None),
        ("welcome", false, None),
        ("board", true, None),
        (
            "filtered",
            true,
            Some(|_, cx| {
                state(cx).update(cx, |s, cx| {
                    s.toggle_value("設備", "SL2", cx);
                    s.set_period(gb_core::board::Period::Last { days: 7 }, cx);
                })
            }),
        ),
        // 数字のパネルを引いている途中（落とす先の影と、先に動いたほかのパネル）
        (
            "drag",
            true,
            Some(|window, cx| {
                use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, PlatformInput, point};
                let at = |x: f32, y: f32| point(px(x), px(y));
                let (x0, y0) = (272.0 + 60.0, 128.0 + 42.0 + 22.0);
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position: at(x0, y0),
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                for k in 1..=12 {
                    let f = k as f32 / 12.0;
                    window.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position: at(x0 + 980.0 * f, y0 + 200.0 * f),
                            pressed_button: Some(MouseButton::Left),
                            modifiers: Modifiers::default(),
                        }),
                        cx,
                    );
                }
            }),
        ),
        // 「＋ 絞る」: ボードに無い列（直）の値を件数つきで選ぶ
        ("picker", true, Some(|window, cx| open_filter(window, cx, Some("直")))),
        // 「＋ 絞る」: 数の列は下限・上限を打つ
        ("range", true, Some(|window, cx| open_filter(window, cx, Some("重量kg")))),
        // 「＋ つなぐ」: どの表をつなぐか
        ("linker", true, Some(|window, cx| linker(window, cx, None))),
        // 「＋ つなぐ」: 設備マスタを選んだ（つなぐ列を当てて、横・縦のどちらが向くかを出す）
        ("linkhow", true, Some(|window, cx| linker(window, cx, Some("設備マスタ")))),
        // 設備マスタを 設備 で横につないだ後（左の欄が表ごとに分かれ、足した列でも絞れる）
        // 「＋ つなぐ」: 合金別の目標（設備だけでは決まらないので、設備と合金の 2 列を選んでおく）
        ("linktwo", true, Some(|window, cx| linker(window, cx, Some("合金別の目標")))),
        (
            "linked",
            true,
            Some(|_, cx| {
                let src = master(cx);
                let t = gb_core::load::load(&src.path, &src.table).expect("設備マスタを読めません");
                let link = gb_core::combine::Link::join(src, vec![("設備".into(), "設備".into())]);
                state(cx).update(cx, |s, cx| s.add_link(link, Arc::new(t), cx));
            }),
        ),
        // ページを 2 つにして、2 つ目（品質）を見ている
        ("pages", true, Some(|_, cx| two_pages(cx))),
        // ページの窓（名前・並べ替え・外す）
        (
            "pagemenu",
            true,
            Some(|window, cx| {
                two_pages(cx);
                let v = gb_ui::main_view(window, cx).expect("本体がありません");
                v.update(cx, |me, cx| me.open_page_menu(1, Some(gpui::point(px(420.), px(150.))), cx));
            }),
        ),
        // 足したばかりの空のページ（何をすればよいかの手がかり）
        ("emptypage", true, Some(|_, cx| state(cx).update(cx, |s, cx| s.add_page(cx)))),
        // 色分け（積み上げの横棒・縦棒、項目ごとの線）
        ("split", true, Some(|_, cx| split(cx))),
        // 色分けの値を押して絞った（ほかの色は淡く、凡例に琥珀の輪）
        (
            "splitpick",
            true,
            Some(|_, cx| {
                split(cx);
                state(cx).update(cx, |s, cx| s.toggle_value("合金", "A5052", cx));
            }),
        ),
        // クロス集計の表と、行・列を選ぶ組む欄
        ("cross", true, Some(|_, cx| cross(cx))),
        // 散布図（板厚と重量。合金で色分け）と、横・縦を選ぶ組む欄
        ("scatter", true, Some(|_, cx| scatter(cx, true))),
        // スライサー（設備の CR1・CR2 を選んだ。散布図などほかのパネルが絞られる）
        ("slicer", true, Some(|_, cx| slicer(cx))),
        // 列「合金」を、設備ごとの横棒の上へ引いた途中（受け口が、落とした後の言葉で並ぶ）
        ("colput", true, Some(|window, cx| drag_from_sidebar(window, cx, ALLOY_ROW, (1469.0, 400.0)))),
        // 列「合金」を、下の「新しいパネルとして下に足す」受け口へ引いた途中
        ("colnew", true, Some(|window, cx| drag_from_sidebar(window, cx, ALLOY_ROW, (900.0, 1118.0)))),
        // 列「合金」の行を押した後（その行の下に、パネルにする・絞るが出る）
        ("colclick", true, Some(|window, cx| click_at(window, cx, ALLOY_ROW))),
        // 列「合金」を、絞り込みの帯へ引いた途中
        ("colfilter", true, Some(|window, cx| drag_from_sidebar(window, cx, ALLOY_ROW, (1210.0, 82.0)))),
        // 横棒を外して、Ctrl+Z で戻した後（何を戻したかと「やり直す」。上の ↶ ↷ にも何が戻るかが出る）
        (
            "undo",
            true,
            Some(|_, cx| {
                let id = first_panel(cx, gb_core::board::View::Bar);
                state(cx).update(cx, |s, cx| {
                    s.set_period(gb_core::board::Period::Last { days: 7 }, cx);
                    s.remove_panel(id.expect("横棒がありません"), cx);
                    s.undo(cx);
                })
            }),
        ),
        ("stack", true, Some(|_, cx| state(cx).update(cx, |s, cx| s.set_scroll(true, cx)))),
        ("gantt", true, Some(|_, cx| _ = gantt(cx, None, true))),
        ("ganttweek", true, Some(|_, cx| _ = gantt(cx, Some(gb_core::time::Bucket::Week), false))),
        ("gantthour", true, Some(|_, cx| _ = gantt(cx, Some(gb_core::time::Bucket::Hour), false))),
        ("ganttback", true, Some(|_, cx| gantt_back(cx))),
        // 「＋ パネルを足す」を押した後（足したパネルまで送り、組む欄を開く）
        // 横棒（設備ごとの件数）を同じ帯の左の端へ落とした後（帯の中で並べ替わり、ほかの帯は動かない。v0.11.0）
        ("movebar", true, Some(|_, cx| drop_panel(cx, "設備ごとの件数", |r, _| Rect { x: 0, ..r }))),
        // 数字のパネル（件数）を、推移の帯へ落とした後（帯に入りきらないので、帯の上に段を差し込む。v0.11.0）
        ("kpidrop", true, Some(|_, cx| drop_panel(cx, "件数", |r, b| Rect { x: 4, y: b, ..r }))),
        // 期間の窓（決まった期間・暦の区切り・範囲の暦。v0.11.0）
        ("period", true, Some(|window, cx| click_at(window, cx, (147.0, 81.0)))),
        // 暦の区切り「先月」を選んだ後
        (
            "lastmonth",
            true,
            Some(|_, cx| {
                let latest = state(cx).read(cx).out.as_ref().and_then(|o| o.latest);
                if let Some((_, p)) = gb_core::board::Period::calendar(latest).into_iter().nth(3) {
                    state(cx).update(cx, |s, cx| s.set_period(p, cx));
                }
            }),
        ),
        ("addpanel", true, Some(|_, cx| state(cx).update(cx, |s, cx| s.add_panel(None, cx)))),
        // 分布: 合金ごとの横棒を、板厚の分布にする（組む欄を開く）
        ("hist", true, Some(|_, cx| hist(cx))),
        ("combo", true, Some(|_, cx| combo(cx, false))),
        ("comboedit", true, Some(|_, cx| combo(cx, true))),
        ("pareto", true, Some(|_, cx| pareto(cx))),
        // 推移へ「良品」を引いた途中（「線を重ねる（複合グラフに）」が出る）
        ("comboput", true, Some(|window, cx| drag_from_sidebar(window, cx, GOOD_ROW, (734.0, 400.0)))),
        (
            "editor",
            true,
            Some(|_, cx| {
                let id = first_panel(cx, gb_core::board::View::Bar);
                state(cx).update(cx, |s, cx| s.set_editing(id, cx))
            }),
        ),
    ]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = PathBuf::from(args.get(1).cloned().unwrap_or_else(|| "shots".into()));
    let arg = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    let sizes: Vec<(f32, f32)> =
        arg("--sizes").unwrap_or_else(|| "1728x1152,1536x864,1280x720".into()).split(',').filter_map(parse_size).collect();
    let want: Option<Vec<String>> = arg("--scenes").map(|s| s.split(',').map(str::to_string).collect());
    std::fs::create_dir_all(&out).expect("出力フォルダを作れません");
    let work = std::env::temp_dir().join(format!("gb-shoot-{}", std::process::id()));
    let font = std::env::var("GB_UI_FONT").unwrap_or_else(|_| "Noto Sans CJK JP".into());
    let mut failed = 0;
    for (name, open, run) in scenes() {
        if want.as_ref().is_some_and(|w| !w.iter().any(|x| x == name)) {
            continue;
        }
        for &(w, h) in &sizes {
            let ts = Arc::new(gpui_wgpu::CosmicTextSystem::new(&font));
            let mut cx = HeadlessAppContext::with_platform(ts, Arc::new(gb_ui::Assets), gpui_platform::current_headless_renderer);
            let home = work.join(format!("{name}-{w}"));
            let splash = name == "splash";
            let win = cx
                .open_window(size(px(w), px(h)), move |window, cx| {
                    gb_ui::init(cx);
                    install(cx, home, false);
                    cx.new(|cx| gb_ui::main_root(window, cx))
                })
                .expect("窓を作れません");
            cx.simulate_window_scale_factor_change(win.into(), 1.25);
            let done = |cx: &mut HeadlessAppContext| {
                cx.update(|cx| {
                    let s = state(cx).read(cx);
                    s.busy.is_none() && !s.computing && (s.out.is_some() || s.error.is_some())
                })
            };
            if splash {
                cx.update_window(win.into(), |_, window, cx| {
                    let st = state(cx);
                    window.replace_root(cx, move |_, cx| Splash::new(st, gb_ui::ICON_PNG.to_vec(), cx));
                })
                .expect("起動画面を出せません");
            }
            if open {
                cx.update(|cx| state(cx).update(cx, |s, cx| s.open_sample(cx)));
                if !pump(&mut cx, Duration::from_secs(60), &done) {
                    eprintln!("{name}-{w}: 60 秒で読み終わりませんでした（そのまま撮ります）");
                }
            }
            if let Some(run) = run {
                cx.update_window(win.into(), |_, window, cx| run(window, cx)).expect("場面を動かせません");
                pump(&mut cx, Duration::from_secs(30), &done);
            }
            pump(&mut cx, Duration::from_millis(if splash { 300 } else { 400 }), &|_| false);
            match cx.capture_screenshot(win.into()) {
                Ok(img) => {
                    let f = out.join(format!("{name}-{}.png", w as u32));
                    img.save(&f).expect("画像を書けません");
                    println!("{}", f.display());
                }
                Err(e) => {
                    eprintln!("{name}-{w}: 撮れません: {e}");
                    failed += 1;
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    if failed > 0 {
        std::process::exit(1);
    }
}

/// 見出しが title のパネルを、to（今の置き場所と、2 つ目の帯の上の段）で決めた所へ落とす（落としたときと同じ道）。
fn drop_panel(cx: &mut gpui::App, title: &str, to: fn(Rect, u16) -> Rect) {
    let found = state(cx).read(cx).board.as_ref().and_then(|b| {
        let rects = b.rects();
        let band = rects.iter().map(|r| r.y).filter(|&y| y > 0).min()?;
        let i = b.panels.iter().position(|p| p.title() == title)?;
        Some((b.panels[i].id, to(rects[i], band)))
    });
    if let Some((id, at)) = found {
        state(cx).update(cx, |s, cx| s.place_panel(id, at, cx));
    }
}
