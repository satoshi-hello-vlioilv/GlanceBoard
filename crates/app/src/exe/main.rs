#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! GlanceBoard を起こす。起動画面を出し、覚えを読み・前のファイルを開き・数え終えたら本体の画面へ替える。

use gb_ui::views::splash::Splash;
use gb_ui::{state, Assets, APP_ID, ICON_PNG, NAME, SUBTITLE};
use gpui::{px, size, AppContext, AsyncApp, Bounds, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions};
use std::time::Duration;

/// 起動画面が済むのを待ち、本体の画面へ替える。
async fn watch(win: WindowHandle<Splash>, cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(Duration::from_millis(50)).await;
        let r = cx.update_window(win.into(), |_, window, cx| {
            let ready = win.read(cx).map(|s| s.ready(cx)).unwrap_or(false);
            if ready {
                window.replace_root(cx, gb_ui::main_root);
            }
            ready
        });
        if !matches!(r, Ok(false)) {
            return; // 替えた、または窓が閉じた
        }
    }
}

fn main() {
    gpui_platform::application().with_assets(Assets).run(|cx| {
        gb_ui::init(cx);
        let st = state::install(cx, gb_core::store::home(), true);
        let bounds = Bounds::centered(None, size(px(1600.), px(1000.)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions { title: Some(format!("{NAME} — {SUBTITLE}").into()), ..Default::default() }),
            window_bounds: Some(WindowBounds::Maximized(bounds)),
            window_min_size: Some(size(px(960.), px(640.))),
            app_id: Some(APP_ID.into()),
            ..Default::default()
        };
        let opening = cx.open_window(options, move |_, cx| cx.new(|cx| Splash::new(st, ICON_PNG.to_vec(), cx)));
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
        cx.spawn(async move |cx| {
            if let Ok(win) = opening.await {
                watch(win, cx).await
            }
        })
        .detach();
    });
}
