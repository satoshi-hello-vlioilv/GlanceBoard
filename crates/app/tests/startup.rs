//! 起動画面から本体の画面へ移るかの試験（窓を出さない試験用の GPUI で、本物の起動の流れを動かす）。

use gb_ui::startup::{self, Switch};
use gb_ui::views::splash::{MIN_SHOW, Splash};
use gb_ui::{ICON_PNG, state};
use gpui::{AppContext, TestAppContext};
use std::time::{Duration, Instant};

/// 窓の根が本体の画面（部品集の Root）か。
fn root_is_main(cx: &mut TestAppContext) -> bool {
    let w = cx.windows()[0];
    cx.update(|cx| w.update(cx, |root, _, _| root.downcast::<gpui_component::Root>().is_ok()).unwrap_or(false))
}

/// 前に開いたファイルが無い（初めて起こした）ときに、本体の画面へ移るまでの時間を量る。
/// 移れなければ None。
fn time_to_main(limit: Duration, open_sample: bool) -> Option<Duration> {
    let mut cx = TestAppContext::single();
    let home = std::env::temp_dir().join(format!("gb-startup-{}-{open_sample}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let st = cx.update(|cx| {
        gb_ui::init(cx);
        let st = state::install(cx, home.clone(), true);
        if open_sample {
            st.update(cx, |s, cx| s.open_sample(cx));
        }
        st
    });
    // 起動画面は作られたときから時間を数える。量りはその前から始め、起動画面の時間より短く量らないようにする
    let t0 = Instant::now();
    let win = cx.add_window(|_, cx| Splash::new(st.clone(), ICON_PNG.to_vec(), cx));
    cx.update(|cx| cx.spawn(async move |cx| startup::watch(win, cx).await).detach());
    let mut got = None;
    while t0.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(20));
        cx.executor().advance_clock(startup::POLL);
        cx.run_until_parked();
        if root_is_main(&mut cx) {
            got = Some(t0.elapsed());
            if open_sample {
                assert!(cx.read(|cx| st.read(cx).data.is_some()), "ファイルを読み終える前に移った");
            }
            break;
        }
    }
    let _ = std::fs::remove_dir_all(&home);
    got
}

fn assert_switches(open_sample: bool) {
    let limit = MIN_SHOW + Duration::from_secs(10);
    let took = time_to_main(limit, open_sample);
    eprintln!("本体の画面まで: {took:?}（ファイルを読む: {open_sample}、起動画面の最短 {MIN_SHOW:?}）");
    let took = took.unwrap_or_else(|| panic!("{limit:?} たっても起動画面のまま（本体の画面へ移らない）"));
    assert!(took >= MIN_SHOW, "起動画面が短すぎます: {took:?}");
}

/// 初めて起こした（前に開いたファイルが無い）とき。
#[test]
fn splash_switches_to_main_view() {
    assert_switches(false);
}

/// ファイルを読んでボードを数えてから移るとき。
#[test]
fn splash_switches_after_loading_a_file() {
    assert_switches(true);
}

#[test]
fn try_switch_reports_waiting_before_min_show() {
    let mut cx = TestAppContext::single();
    let home = std::env::temp_dir().join(format!("gb-startup-w-{}", std::process::id()));
    let st = cx.update(|cx| {
        gb_ui::init(cx);
        state::install(cx, home.clone(), false)
    });
    let win = cx.add_window(|_, cx| Splash::new(st, ICON_PNG.to_vec(), cx));
    assert_eq!(cx.update(|cx| startup::try_switch(win, cx)), Switch::Waiting);
    let _ = std::fs::remove_dir_all(&home);
}

/// 原因の確かめ: 窓を動かしている最中（update_window の中）は、その窓の根を WindowHandle::read で読めない。
/// 起動画面の「済んだか」は、窓を動かす前に読むこと。
#[test]
fn splash_is_unreadable_inside_its_own_window_update() {
    let mut cx = TestAppContext::single();
    let home = std::env::temp_dir().join(format!("gb-startup-r-{}", std::process::id()));
    let st = cx.update(|cx| {
        gb_ui::init(cx);
        state::install(cx, home.clone(), false)
    });
    let win = cx.add_window(|_, cx| Splash::new(st, ICON_PNG.to_vec(), cx));
    let outside = cx.update(|cx| win.read(cx).is_ok());
    let inside = cx.update(|cx| cx.update_window(win.into(), |_, _, cx| win.read(cx).is_ok()).unwrap());
    assert!(outside, "窓の外からは読める");
    assert!(!inside, "窓の中からは読めない（GPUI の決まり）");
    let _ = std::fs::remove_dir_all(&home);
}
