#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! GlanceBoard を起こす。起動画面を出し、覚えを読み・前のファイルを開き・数え終えたら本体の画面へ替える。

use gb_ui::views::splash::Splash;
use gb_ui::{APP_ID, Assets, ICON_PNG, NAME, SUBTITLE, VERSION_LABEL, startup, state};
use gpui::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

fn main() {
    gpui_platform::application().with_assets(Assets).run(|cx| {
        gb_ui::init(cx);
        let st = state::install(cx, gb_core::store::home(), true);
        let bounds = Bounds::centered(None, size(px(1600.), px(1000.)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions { title: Some(format!("{NAME} {VERSION_LABEL} — {SUBTITLE}").into()), ..Default::default() }),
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
        let check = startup::check_limit();
        if let Some(limit) = check {
            startup::arm_check(limit);
        }
        cx.spawn(async move |cx| {
            let done = match opening.await {
                Ok(win) => startup::watch(win, cx).await,
                Err(_) => startup::Switch::Closed,
            };
            if check.is_some() {
                startup::finish_check(done, cx).await;
            }
        })
        .detach();
    });
}
