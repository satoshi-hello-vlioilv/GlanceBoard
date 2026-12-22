//! GlanceBoard の画面（GPUI）。起動は `exe/main.rs`、絵の確かめは `examples/shoot.rs`。

pub mod startup;
pub mod state;
pub mod theme;
pub mod views;
pub mod widgets;

#[cfg(test)]
mod icon;

pub mod assets;
pub use assets::Assets;

use gpui::{App, Image, ImageFormat};
use std::sync::Arc;

/// アプリの名前（窓の題・起動画面・アイコンの資料で同じ物を使う）。
pub const NAME: &str = "GlanceBoard";
/// 名前の下の一言。
pub const SUBTITLE: &str = "ひと目で分かるダッシュボード";
/// 版（Cargo.toml の版。変更のたびに上げ、CHANGELOG.md に何が変わったかを書く）。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 画面に出す版の書き方。Release のタグ（v0.1.1）と同じ形にして、見比べやすくする。
pub const VERSION_LABEL: &str = concat!("v", env!("CARGO_PKG_VERSION"));
/// 窓の識別（Linux のデスクトップ）。
pub const APP_ID: &str = "dev.glanceboard.GlanceBoard";
/// アイコン（build.rs が描いた 256px の PNG）。
pub const ICON_PNG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));

pub fn icon() -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, ICON_PNG.to_vec()))
}

/// 窓を開く前に 1 度だけ呼ぶ（部品・色・キー）。
pub fn init(cx: &mut App) {
    gpui_component::init(cx);
    // 部品の言葉（暦の曜日・月の名前など）を日本語に
    gpui_component::set_locale("ja");
    theme::apply(cx);
    views::bind_keys(cx);
}

/// 画面の根（部品集の Root の中に本体）。起動画面から差し替えるとき（`Window::replace_root`）と撮影で使う。
pub fn main_root(window: &mut gpui::Window, cx: &mut gpui::Context<gpui_component::Root>) -> gpui_component::Root {
    use gpui::AppContext;
    let v = cx.new(|cx| views::MainView::new(icon(), window, cx));
    gpui_component::Root::new(v, window, cx)
}

/// 窓の本体（撮影・確かめで、本体の窓〈「＋ 絞る」など〉を開くのに使う）。
pub fn main_view(window: &gpui::Window, cx: &App) -> Option<gpui::Entity<views::MainView>> {
    window.root::<gpui_component::Root>()??.read(cx).view().clone().downcast::<views::MainView>().ok()
}
