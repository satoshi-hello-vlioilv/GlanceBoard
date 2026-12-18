//! 画面の撮影（窓を出さずに描いて PNG にする。見直し・見比べに使う）。
//!
//!     cargo run -p glanceboard --example shoot -- <出力フォルダ> [--scenes splash,welcome,board] [--sizes 1728x1152,1536x864,1280x720]
//!
//! 大きさは 2160×1440・表示倍率 125% の PC と同じ（1728×1152 の論理 px を 1.25 倍で描く）。
//! 見本のデータは作り物（gb_core::sample）。場面ごとに新しい覚えの置き場で撮る。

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

/// 見本のファイルの、ほかの表（設備マスタ）。
fn master(cx: &gpui::App) -> gb_core::board::SourceRef {
    let path = state(cx).read(cx).data.as_ref().expect("データがありません").source.path.clone();
    gb_core::board::SourceRef { path, table: "設備マスタ".into() }
}

fn linker(window: &mut Window, cx: &mut gpui::App, pick: bool) {
    let v = gb_ui::main_view(window, cx).expect("本体がありません");
    let s = pick.then(|| master(cx));
    v.update(cx, |me, cx| {
        me.open_linker(None, cx);
        if let Some(s) = s {
            me.pick_table(s, cx);
        }
    });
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
                let (x0, y0) = (272.0 + 60.0, 128.0 + 22.0);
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
        ("linker", true, Some(|window, cx| linker(window, cx, false))),
        // 「＋ つなぐ」: 設備マスタを選んだ（つなぐ列を当てて、横・縦のどちらが向くかを出す）
        ("linkhow", true, Some(|window, cx| linker(window, cx, true))),
        // 設備マスタを 設備 で横につないだ後（左の欄が表ごとに分かれ、足した列でも絞れる）
        (
            "linked",
            true,
            Some(|_, cx| {
                let src = master(cx);
                let t = gb_core::load::load(&src.path, &src.table).expect("設備マスタを読めません");
                let link = gb_core::combine::Link::Join { source: src, left: "設備".into(), right: "設備".into() };
                state(cx).update(cx, |s, cx| s.add_link(link, Arc::new(t), cx));
            }),
        ),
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
