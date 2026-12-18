//! 起動の流れ: 起動画面（`Splash`）を出し、段が済んだら本体の画面（`main_root`）へ差し替える。
//! 窓（exe）と試験（tests/startup.rs）が同じ物を使う。

use crate::views::splash::Splash;
use gpui::{App, AppContext, AsyncApp, WindowHandle};
use std::time::Duration;

/// 起動画面が済んだかを見る間隔。
pub const POLL: Duration = Duration::from_millis(50);

/// 1 回見た結果。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Switch {
    /// まだ（起動画面のまま）
    Waiting,
    /// 本体の画面へ替えた
    Switched,
    /// 窓が無い（閉じた）
    Closed,
}

/// 起動画面が済んでいれば本体の画面へ替える。
///
/// 「済んだか」は窓を動かす前に読む。窓を動かしている最中（`update_window` の中）は、
/// その窓の根を `WindowHandle::read` で読めず、ずっと「まだ」になってしまう（v0.1.0 の起動画面で固まる不具合）。
pub fn try_switch(win: WindowHandle<Splash>, cx: &mut App) -> Switch {
    let Ok(ready) = win.read_with(cx, |s, cx| s.ready(cx)) else { return Switch::Closed };
    if !ready {
        return Switch::Waiting;
    }
    match cx.update_window(win.into(), |_, window, cx| window.replace_root(cx, crate::main_root)) {
        Ok(_) => Switch::Switched,
        Err(_) => Switch::Closed,
    }
}

/// 替えるか窓が閉じるまで見続ける。
pub async fn watch(win: WindowHandle<Splash>, cx: &mut AsyncApp) -> Switch {
    loop {
        cx.background_executor().timer(POLL).await;
        match cx.update(|cx| try_switch(win, cx)) {
            Switch::Waiting => {}
            done => return done,
        }
    }
}

/// 起動の確かめ（CI 用）。環境変数 `GB_STARTUP_CHECK` に秒数があれば、
/// 本体の画面へ移って少し描いたら 0 で終わり、その秒数のうちに移らなければ 3 で終わる。
pub const CHECK_ENV: &str = "GB_STARTUP_CHECK";
/// 本体の画面へ移ってから終えるまで待つ時間（実際に描けることも確かめる）。
pub const CHECK_SETTLE: Duration = Duration::from_secs(2);
pub const CHECK_TIMEOUT: i32 = 3;
pub const CHECK_CLOSED: i32 = 4;

pub fn check_limit() -> Option<Duration> {
    std::env::var(CHECK_ENV).ok()?.trim().parse::<u64>().ok().map(Duration::from_secs)
}

/// 期限を見張る。画面の側が固まっていても終われるよう、別の糸で待つ。
pub fn arm_check(limit: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(limit);
        eprintln!("起動の確かめ: {} 秒たっても本体の画面へ移りません", limit.as_secs());
        std::process::exit(CHECK_TIMEOUT);
    });
}

/// 移り終えたあとの確かめの締め。
pub async fn finish_check(done: Switch, cx: &mut AsyncApp) -> ! {
    if done != Switch::Switched {
        eprintln!("起動の確かめ: 本体の画面へ移る前に窓が閉じました");
        std::process::exit(CHECK_CLOSED);
    }
    cx.background_executor().timer(CHECK_SETTLE).await;
    eprintln!("起動の確かめ: 本体の画面へ移りました");
    std::process::exit(0);
}
