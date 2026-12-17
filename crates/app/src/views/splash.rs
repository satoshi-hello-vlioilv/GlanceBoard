//! 起動画面。進み具合は本当にしている仕事だけで言う（作った待ち時間で飾らない）:
//! ① 覚え（ボードと最近のファイル）を読む ② 前に開いていたファイルを読む ③ ボードを数える。
//! 済んだら窓（exe）が画面の根を差し替える（`ready`）。速く済んでも、名乗りが読める短い間（MIN_SHOW）は出す。
//! 地はアイコンと同じ藍→青緑。名乗り（アイコン・名前・ひとこと）を中央に大きく、その下に段を横に 3 つ。

use crate::state::AppState;
use crate::theme::{alpha, c, fs, pal, u};
use gpui::prelude::*;
use gpui::{Context, Entity, FontWeight, Image, ImageFormat, Task, Window, div, img, linear_color_stop, linear_gradient, relative};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 起動画面を出しておく最短の長さ（名乗りが読める間）。
pub const MIN_SHOW: Duration = Duration::from_millis(900);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Wait,
    Now,
    Ok,
    /// 注意しつつ進む（開けなかった → 開く画面へ）
    Warn,
}

/// 段 1 つ（題・いまの文・状態）。
pub struct Step {
    pub title: &'static str,
    pub detail: String,
    pub stage: Stage,
}

/// 状態から段を読む。
pub fn steps(s: &AppState) -> Vec<Step> {
    let boards = s.saved.boards.len();
    let recent = s.saved.recent.len();
    let memory =
        Step { title: "覚えを読む", detail: format!("ボード {boards} 枚・最近のファイル {recent} 件"), stage: Stage::Ok };
    let file = match (&s.busy, &s.data, &s.error) {
        (Some(b), _, _) => Step { title: "ファイルを読む", detail: format!("{b}…"), stage: Stage::Now },
        (None, Some(d), _) => Step {
            title: "ファイルを読む",
            detail: format!(
                "{} · {} 行（{:.1} 秒）",
                d.source.label(),
                gb_core::fmt::grouped(d.table.rows as f64, 0),
                d.took.as_secs_f32()
            ),
            stage: Stage::Ok,
        },
        (None, None, Some((t, _))) => {
            Step { title: "ファイルを読む", detail: format!("{t}（開く画面へ）"), stage: Stage::Warn }
        }
        (None, None, None) => {
            Step { title: "ファイルを読む", detail: "前に開いていたファイルはありません".into(), stage: Stage::Ok }
        }
    };
    let board = match (&s.data, s.computing, &s.out) {
        (None, _, _) if file.stage == Stage::Now => Step { title: "ボードを数える", detail: String::new(), stage: Stage::Wait },
        (None, _, _) => Step { title: "ボードを数える", detail: "開く画面を出します".into(), stage: Stage::Ok },
        (Some(_), true, _) | (Some(_), _, None) => {
            Step { title: "ボードを数える", detail: "パネルごとに数えています…".into(), stage: Stage::Now }
        }
        (Some(_), false, Some(o)) => Step {
            title: "ボードを数える",
            detail: format!("パネル {} 枚 · {} 行", o.panels.len(), gb_core::fmt::grouped(o.rows as f64, 0)),
            stage: Stage::Ok,
        },
    };
    vec![memory, file, board]
}

/// 起動画面。
pub struct Splash {
    state: Entity<AppState>,
    icon: Arc<Image>,
    started: Instant,
    _tick: Task<()>,
}

impl Splash {
    pub fn new(state: Entity<AppState>, icon_png: Vec<u8>, cx: &mut Context<Self>) -> Self {
        // 100ms ごとに描き直す（いまの段の印が息をする）
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Splash { state, icon: Arc::new(Image::from_bytes(ImageFormat::Png, icon_png)), started: Instant::now(), _tick: tick }
    }

    /// 画面へ差し替えてよいか（段がすべて済み、短い間を出した）。
    pub fn ready(&self, cx: &gpui::App) -> bool {
        self.started.elapsed() >= MIN_SHOW && steps(self.state.read(cx)).iter().all(|s| matches!(s.stage, Stage::Ok | Stage::Warn))
    }
}

impl Render for Splash {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let steps = steps(self.state.read(cx));
        let t = self.started.elapsed().as_secs_f32();
        let breathe = 0.55 + 0.45 * (0.5 - 0.5 * (t / 1.2 * std::f32::consts::TAU).cos());
        let leg = |i: usize, s: &Step| {
            let (mark, ring, ink) = match s.stage {
                Stage::Ok => ("✓", alpha(0xffffff, 1.), c(pal::HERO_A)),
                Stage::Warn => ("!", c(pal::PICK), c(0x3b2300)),
                Stage::Now => ("", alpha(0xffffff, breathe), c(pal::HERO_A)),
                Stage::Wait => ("", alpha(0xffffff, 0.25), c(pal::HERO_A)),
            };
            let filled = matches!(s.stage, Stage::Ok | Stage::Warn);
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(u(6.))
                .w(u(220.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(u(28.))
                        .rounded(u(14.))
                        .border_2()
                        .border_color(ring)
                        .when(filled, |d| d.bg(ring))
                        .text_color(ink)
                        .text_size(u(fs::MD))
                        .font_weight(FontWeight::BOLD)
                        .child(if filled { mark.to_string() } else { format!("{}", i + 1) })
                        .when(!filled, |d| d.text_color(alpha(0xffffff, 0.9))),
                )
                .child(
                    div()
                        .text_size(u(fs::MD))
                        .font_weight(if s.stage == Stage::Now { FontWeight::BOLD } else { FontWeight::NORMAL })
                        .text_color(alpha(0xffffff, if s.stage == Stage::Wait { 0.7 } else { 1. }))
                        .child(s.title),
                )
                .child(
                    div()
                        .h(u(36.))
                        .text_center()
                        .text_size(u(fs::SM))
                        .text_color(alpha(0xffffff, 0.82))
                        .line_height(relative(1.4))
                        .child(s.detail.clone()),
                )
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(linear_gradient(135., linear_color_stop(c(pal::HERO_A), 0.), linear_color_stop(c(pal::HERO_B), 1.)))
            .text_color(c(0xffffff))
            .child(img(self.icon.clone()).size(u(104.)))
            .child(div().mt(u(22.)).text_size(u(44.)).font_weight(FontWeight::BOLD).line_height(relative(1.1)).child(crate::NAME))
            .child(div().mt(u(6.)).text_size(u(17.)).text_color(alpha(0xffffff, 0.86)).child(crate::SUBTITLE))
            .child(div().mt(u(44.)).flex().gap(u(8.)).children(steps.iter().enumerate().map(|(i, s)| leg(i, s))))
            .child(
                div()
                    .absolute()
                    .bottom(u(20.))
                    .right(u(24.))
                    .text_size(u(fs::SM))
                    .text_color(alpha(0xffffff, 0.75))
                    .child(format!("版 {}", env!("CARGO_PKG_VERSION"))),
            )
    }
}
