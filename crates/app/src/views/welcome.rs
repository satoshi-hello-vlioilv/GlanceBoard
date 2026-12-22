//! ようこその面（ファイルを開いていないとき）。次にすることを 1 つに絞って大きく出す:
//! 「ファイルをここへ落とす／選ぶ」。初めての人には「見本で試す」、続きの人には「最近のファイル」。
//! 開けなかったときは、その訳と次にすることを同じ面の上に出す（別の小窓で隠さない）。

use super::pick_file;
use crate::state::state;
use crate::theme::{alpha, c, fs, pal, u};
use crate::widgets::{self, Ico, btn, btn_primary, card, heading, tip};
use gpui::prelude::*;
use gpui::{App, FontWeight, Image, div, img};
use std::sync::Arc;

fn how(n: &str, title: &str, text: &str) -> gpui::Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .gap(u(10.))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(u(24.))
                .rounded(u(12.))
                .bg(c(pal::ACC_SOFT))
                .text_color(c(pal::ACC))
                .text_size(u(fs::SM))
                .font_weight(FontWeight::BOLD)
                .child(n.to_string()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(u(2.))
                .child(div().text_size(u(fs::MD)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
                .child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child(text.to_string())),
        )
}

pub fn welcome(icon: Arc<Image>, cx: &App) -> impl IntoElement + use<> {
    let s = state(cx).read(cx);
    let busy = s.busy.clone();
    let error = s.error.clone();
    let recent = s.saved.recent.clone();

    let drop = card()
        .id("drop")
        .flex()
        .flex_col()
        .items_center()
        .gap(u(14.))
        .py(u(40.))
        // 点線の枠は「ここへ落とせる」の決まった形（Web のアップロード欄と同じ）
        .border_2()
        .border_dashed()
        .border_color(c(pal::ACC_LINE))
        .bg(c(pal::PANE))
        .hover(|s| s.border_color(c(pal::ACC)))
        .drag_over::<gpui::ExternalPaths>(|st, _, _, _| st.bg(c(pal::DROP)).border_color(c(pal::OK)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(u(56.))
                .rounded_full()
                .bg(c(pal::ACC_SOFT))
                .child(widgets::icon(Ico::Open, 26.).text_color(c(pal::ACC))),
        )
        .child(div().text_size(u(fs::XL)).font_weight(FontWeight::SEMIBOLD).child("Parquet・SQLite のファイルを、ここへ落とす"))
        .child(
            div()
                .text_size(u(fs::SM))
                .text_color(c(pal::SUB))
                .child(".parquet・.sqlite・.sqlite3・.db（表がいくつあっても、いちばん大きい表から見せます）"),
        )
        .child(
            div()
                .flex()
                .gap(u(10.))
                .mt(u(6.))
                .child(btn_primary("open", "ファイルを選ぶ").h(u(36.)).px(u(18.)).tooltip(tip("Ctrl+O")).on_click(|_, _, cx| pick_file(cx)))
                .child(
                    btn("sample", "見本で試す")
                        .h(u(36.))
                        .px(u(18.))
                        .tooltip(tip("作り物の仕上ラインの作業実績（6,000 行）でボードを見る"))
                        .on_click(|_, _, cx| state(cx).update(cx, |s, cx| s.open_sample(cx))),
                ),
        )
        .when_some(busy, |d, b| d.child(div().text_size(u(fs::MD)).text_color(c(pal::ACC)).child(format!("{b}…"))));

    let err = error.map(|(t, why)| {
        div()
            .flex()
            .flex_col()
            .gap(u(4.))
            .p(u(14.))
            .rounded(u(10.))
            .border_1()
            .border_color(c(pal::BAD_LINE))
            .bg(c(pal::BAD_SOFT))
            .child(div().text_size(u(fs::MD)).font_weight(FontWeight::SEMIBOLD).text_color(c(pal::BAD)).child(t))
            .child(div().text_size(u(fs::SM)).text_color(c(pal::TXT)).child(why))
            .child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child("ほかのファイルを選ぶか、見本で試してください。"))
    });

    let rows = recent.iter().enumerate().map(|(i, p)| {
        let exists = p.exists();
        let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let folder = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
        let when = gb_core::load::modified(p)
            .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| gb_core::time::short(gb_core::time::utc_to_local(d.as_millis() as i64), gb_core::time::now()))
            .unwrap_or_default();
        let path = p.clone();
        let row = div()
            .id(("recent", i))
            .flex()
            .items_center()
            .gap(u(12.))
            .h(u(48.))
            .px(u(14.))
            .rounded(u(8.))
            .child(widgets::icon(Ico::Table, 18.).text_color(c(pal::ACC)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(u(fs::MD)).font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(
                        div()
                            .text_size(u(fs::XS))
                            .text_color(c(pal::FAINT))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(folder),
                    ),
            );
        if exists {
            row.cursor_pointer()
                .hover(|s| s.bg(c(pal::ACC_SOFT)))
                .child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child(format!("更新 {when}")))
                .on_click(move |_, _, cx| {
                    let p = path.clone();
                    state(cx).update(cx, |s, cx| s.open(p, cx))
                })
        } else {
            row.opacity(0.6).child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child("見つかりません")).child(
                btn("forget", "一覧から外す").on_click(move |_, _, cx| {
                    let p = path.clone();
                    state(cx).update(cx, |s, cx| s.forget(&p, cx))
                }),
            )
        }
    });
    let recent_card = (!recent.is_empty()).then(|| {
        div().flex().flex_col().gap(u(6.)).child(heading("最近のファイル")).child(card().p(u(6.)).flex().flex_col().children(rows))
    });

    // 地は上から淡い藍が消えていく色（入り口に明るさと奥行きを足す。読む所の字の地は白い面のまま）
    let glow = gpui::linear_gradient(180., gpui::linear_color_stop(c(pal::ACC_SOFT), 0.), gpui::linear_color_stop(c(pal::BG), 0.55));
    div().id("welcome").size_full().flex().flex_col().justify_center().overflow_y_scroll().bg(glow).child(
        div()
            .flex()
            .flex_col()
            .gap(u(22.))
            .w_full()
            .max_w(u(880.))
            .mx_auto()
            .px(u(24.))
            .py(u(48.))
            .child(
                div().flex().items_center().gap(u(16.)).child(img(icon).size(u(60.))).child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(u(10.))
                                .child(div().text_size(u(28.)).font_weight(FontWeight::BOLD).child(crate::NAME))
                                .child(div().text_size(u(fs::SM)).text_color(c(pal::SUB)).child(crate::VERSION_LABEL)),
                        )
                        .child(div().text_size(u(fs::LG)).text_color(c(pal::SUB)).child(crate::SUBTITLE)),
                ),
            )
            .children(err)
            .child(drop)
            .children(recent_card)
            .child(
                div()
                    .flex()
                    .gap(u(16.))
                    .p(u(16.))
                    .rounded(u(10.))
                    .bg(alpha(pal::ACC, 0.04))
                    .child(how("1", "開く", "ファイルを落とすか選ぶと、表の形からボードを自動で組みます"))
                    .child(how("2", "絞る", "期間を選び、横棒を押すと、ボード全体がその値で絞られます"))
                    .child(how("3", "組み直す", "左の列をボードへ引くか、パネルの ✎ で見せ方と数え方を変えます。変えた物は自動で覚えます")),
            ),
    )
}
