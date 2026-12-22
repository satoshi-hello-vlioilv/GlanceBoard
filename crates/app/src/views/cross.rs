//! 2 つの項目で数えた答え（gb_core::query::Cross）を描く: 凡例・色分けの横棒（積み上げ）・色分けの推移・クロス集計の表。
//!
//! 決め:
//! - 色は値ごとに 1 つ（表全体で多い順の n 番目 → pal::SERIES の n 番目。1 番目は藍 = 色分けしないときと同じ色）。
//!   だから絞っても・期間を変えても・別のパネルでも、同じ値は同じ色（色で覚えた値を探し直さずに済む。v0.6.1 R1）。
//!   表全体の上位に入らない値は、そのパネルで空いた色を順に使う。「ほか」は灰。
//! - 凡例はグラフの上に 1 行（目が先に通る所。どの色が何かを知ってから棒を読む。下に置くと、読み終えてから戻る）。
//!   押すとその値でボードを絞る（棒を押すのと同じ。絞った値は琥珀の輪、ほかは淡く）。
//! - 横棒の長さと右の数は行の合計（色分けしない横棒と同じ読み方。中の割合は色の幅で）。
//! - クロス集計の升は値が大きいほど濃い藍（濃さで多い所を先に拾える。正確な数は字で）。濃い升の字は白。
//!   「計」は足せる数え方だけ（平均などは「全体」= 行・列をまとめて数え直した値。足した値ではない）。

use super::charts::{self, Line, Points, value_text};
use super::panel::{label_width, unit};
use crate::state::state;
use crate::theme::{Nums, alpha, c, fs, pal, u};
use crate::widgets::tip;
use gb_core::board::{Board, Panel, View};
use gb_core::query::{Cross, Key};
use gpui::prelude::*;
use gpui::{AnyElement, Div, FontWeight, SharedString, div, relative};

/// 色分けの項目それぞれの色（keys と同じ順）。order は表全体の値と件数（多い順。ColumnStat::top）。
pub fn inks(keys: &[Key], order: &[(String, usize)]) -> Vec<u32> {
    let n = pal::SERIES.len();
    let rank = |k: &Key| match k {
        Key::Text(v) => order.iter().position(|(o, _)| o.as_str() == &**v).filter(|&r| r < n),
        _ => None,
    };
    let fixed: Vec<Option<usize>> = keys.iter().map(rank).collect();
    let mut free = (0..n).filter(|i| !fixed.contains(&Some(*i)));
    keys.iter()
        .zip(&fixed)
        .enumerate()
        .map(|(j, (k, f))| match (k, f) {
            (Key::Rest(_), _) => pal::REST,
            (_, Some(r)) => pal::SERIES[*r],
            _ => pal::SERIES[free.next().unwrap_or(j % n)],
        })
        .collect()
}

/// 項目が絞り込みの外か（その列で絞っていて、この値は選ばれていない）。
pub fn faded(b: &Board, column: &str, k: &Key) -> bool {
    b.slices(column) && !(k.is_value() && b.is_picked(column, &k.text(None)))
}

/// 押すと、その値でボードを絞る（もう 1 度押すと外す）。
fn toggle(column: &str, k: &Key) -> Option<impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static> {
    let (col, val) = (column.to_string(), k.text(None));
    k.is_value().then_some(move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
        state(cx).update(cx, |s, cx| s.toggle_value(&col, &val, cx))
    })
}

/// 凡例（色と名前）。押すと色分けの値でボードを絞る。keys は色分けの項目（色の順）。
pub fn legend(p: &Panel, keys: &[Key], inks: &[u32], bucket: Option<gb_core::time::Bucket>, b: &Board) -> Div {
    let split = p.split.clone().unwrap_or_default();
    div().flex().flex_wrap().gap_x(u(12.)).gap_y(u(2.)).pb(u(6.)).children(keys.iter().enumerate().map(|(j, k)| {
        let picked = k.is_value() && b.is_picked(&split, &k.text(None));
        let name = k.text(bucket);
        let item = div()
            .id(("legend", p.id * 100 + j as u64))
            .flex()
            .items_center()
            .gap(u(5.))
            .px(u(3.))
            .rounded(u(4.))
            .text_size(u(fs::XS))
            .text_color(c(if picked { pal::PICK_INK } else { pal::SUB }))
            .when(picked, |d| d.font_weight(FontWeight::SEMIBOLD))
            .when(faded(b, &split, k) && !picked, |d| d.opacity(0.5))
            .child(div().size(u(10.)).flex_none().rounded(u(2.)).bg(c(inks[j])).when(picked, |d| d.border_2().border_color(c(pal::PICK))))
            .child(name.clone());
        match toggle(&split, k) {
            Some(on) => item
                .cursor_pointer()
                .hover(|s| s.bg(alpha(pal::ACC, 0.06)))
                .tooltip(tip(if picked {
                    format!("「{name}」の絞り込みを外す")
                } else {
                    format!("「{name}」でボード全体を絞る")
                }))
                .on_click(on),
            None => item.tooltip(tip(format!("色の数に入らなかった {split}（灰色）"))),
        }
    }))
}

/// 凡例の高さ（px）。幅 width に並べて、折り返す行の数で決める（狭いパネルで凡例が 2 行になると、
/// その分だけ中身の行が入らなくなる。1 行と決めて数えると、最後の行が切れていた。v0.10.0 の 9 回目の評価）。
pub fn legend_h(keys: &[Key], bucket: Option<gb_core::time::Bucket>, width: f32) -> f32 {
    let (mut lines, mut x) = (1.0f32, 0.0f32);
    for k in keys {
        let text = k.text(bucket);
        let w = text.chars().map(|ch| if ch.is_ascii() { 0.62 } else { 1.0 }).sum::<f32>() * fs::XS + 10.0 + 5.0 + 6.0;
        if x > 0.0 && x + 12.0 + w > width {
            lines += 1.0;
            x = w;
        } else {
            x += if x > 0.0 { 12.0 } else { 0.0 } + w;
        }
    }
    lines * 18.0 + (lines - 1.0) * 2.0 + 8.0
}

/// 1 行の中身の説明（指を乗せたとき）。
fn breakdown(head: String, x: &Cross, r: usize, ratio: bool, unit: &str) -> String {
    let mut t = head;
    for (j, k) in x.cols.iter().enumerate() {
        if let Some(v) = x.cell(r, j).filter(|v| *v != 0.0) {
            t.push_str(&format!("\n■ {}　{}{unit}", k.text(None), value_text(Some(v), ratio)));
        }
    }
    t
}

/// 色分けの横棒（積み上げ）。行を押すと項目の値で絞る。
/// body_h・panel_h: 中身とパネルの高さ（px）。行は、ふつうの横棒と同じく、詰めて全部を見せ、入らなければ「あと n 本を見る」。
pub fn stacked_bars(p: &Panel, x: &Cross, order: &[(String, usize)], ratio: bool, b: &Board, body_h: f32, size: (f32, f32)) -> AnyElement {
    let (width, panel_h) = (size.0 - 34.0, size.1);
    if x.rows.is_empty() {
        return charts::empty("この期間にはデータがありません").into_any_element();
    }
    let group = p.group.clone().unwrap_or_default();
    let inks = inks(&x.cols, order);
    let u_ = if ratio { "" } else { unit(p).trim() };
    let max = x.row_total.iter().flatten().cloned().fold(0.0f64, f64::max).max(1e-9);
    let names: Vec<String> = x.rows.iter().map(|k| k.text(None)).collect();
    let label_w = label_width(&names);
    // 凡例（折り返した行の数ぶん）を除いた高さに入れる
    let rows =
        super::panel::Rows::fit(names.len(), body_h - legend_h(&x.cols, x.bucket, width), super::panel::BAR_ROW, super::panel::BAR_ROW_MIN);
    let rh = rows.h;
    let mut list = div().flex().flex_col().gap(u(1.));
    for (r, k) in x.rows.iter().enumerate() {
        let total = x.row_total[r];
        let picked = k.is_value() && b.is_picked(&group, &names[r]);
        let soft = faded(b, &group, k) && !picked;
        let width = (total.unwrap_or(0.0).max(0.0) / max).clamp(0.0, 1.0) as f32;
        let sum: f64 = x.row(r).iter().flatten().map(|v| v.max(0.0)).sum::<f64>().max(1e-9);
        let segs = div().h_full().w(relative(width)).min_w(u(2.)).flex().rounded(u(3.)).overflow_hidden().children(
            x.row(r).iter().enumerate().filter(|(_, v)| v.is_some_and(|v| v > 0.0)).map(|(j, v)| {
                let ink = inks[j];
                div()
                    .h_full()
                    .w(relative((v.unwrap_or(0.0) / sum) as f32))
                    .bg(if soft || faded(b, p.split.as_deref().unwrap_or_default(), &x.cols[j]) { alpha(ink, 0.28) } else { c(ink) })
                    .border_r_1()
                    .border_color(c(pal::PANE))
            }),
        );
        let row = div()
            .id(("sbar", p.id * 1000 + r as u64))
            .flex()
            .items_center()
            .gap(u(8.))
            .h(u(rh - 1.))
            .px(u(4.))
            .rounded(u(4.))
            .child(
                div()
                    .w(u(label_w))
                    .max_w(relative(0.4))
                    .flex_none()
                    .text_size(u(fs::SM))
                    .text_color(c(if soft || !k.is_value() { pal::FAINT } else { pal::TXT }))
                    .when(picked, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(names[r].clone()),
            )
            .child(div().flex_1().h(u((rh * 0.5).round().clamp(8.0, 12.0))).rounded(u(3.)).bg(c(pal::LINE2)).child(segs))
            .child(
                div()
                    .w(u(64.))
                    .flex_none()
                    .text_right()
                    .text_size(u(fs::SM))
                    .nums()
                    .text_color(c(if soft { pal::FAINT } else { pal::SUB }))
                    .child(value_text(total, ratio)),
            )
            .tooltip(tip(breakdown(format!("{}　計 {}{u_}", names[r], value_text(total, ratio)), x, r, ratio, u_)));
        list = list.child(match toggle(&group, k) {
            Some(on) => row.cursor_pointer().hover(|s| s.bg(alpha(pal::ACC, 0.06))).on_click(on),
            None => row,
        });
    }
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(legend(p, &x.cols, &inks, x.bucket, b))
        .child(div().flex_1().min_h_0().child(rows.show(("sbars", p.id), list, p, panel_h, "本")))
        .into_any_element()
}

/// 色分けの推移（縦棒は積み上げ・線は項目ごと）。
pub fn trend(p: &Panel, x: &Cross, order: &[(String, usize)], ratio: bool, b: &Board, body_h: f32) -> AnyElement {
    let split = p.split.clone().unwrap_or_default();
    let inks = inks(&x.cols, order);
    let lines = x
        .cols
        .iter()
        .enumerate()
        .map(|(j, k)| Line { name: k.text(None), values: x.col(j).collect(), color: inks[j], soft: faded(b, &split, k) })
        .collect();
    let points = Points {
        labels: x.rows.iter().map(|k| k.text(x.bucket)).collect(),
        lines,
        ratio,
        unit: unit(p).trim().to_string(),
        through: x.through.map(|t| gb_core::time::short(t, t)),
        // 凡例の 1 行（約 26px）を除く
        height: body_h - 26.0,
    };
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(legend(p, &x.cols, &inks, x.bucket, b))
        .child(div().flex_1().min_h_0().child(charts::trend(SharedString::from(format!("trend-{}", p.id)), points, p.view == View::Line)))
        .into_any_element()
}

/// 升の濃さ（0〜1 → 藍の濃さ）。
fn heat(v: f64, max: f64) -> f32 {
    if max <= 0.0 || v <= 0.0 { 0.0 } else { 0.06 + 0.74 * (v / max).clamp(0.0, 1.0) as f32 }
}

/// クロス集計の表。行と列の見出しを押すと、その値で絞る。
/// body_h・panel_h: 中身とパネルの高さ（px）。行は横棒と同じく、入るだけの高さ（26〜44px）で全部を見せ、入らなければ「あと n 行を見る」。
pub fn table(p: &Panel, x: &Cross, ratio: bool, b: &Board, additive: bool, body_h: f32, panel_h: f32) -> AnyElement {
    if x.rows.is_empty() || x.cols.is_empty() {
        return charts::empty("この期間にはデータがありません").into_any_element();
    }
    let (group, split) = (p.group.clone().unwrap_or_default(), p.split.clone().unwrap_or_default());
    let u_ = if ratio { "" } else { unit(p).trim() };
    let total_word = if additive { "計" } else { "全体" };
    let max = x.cells.iter().flatten().cloned().fold(0.0f64, f64::max);
    let names: Vec<String> = x.rows.iter().map(|k| k.text(x.bucket)).collect();
    let corner = format!("{group} ＼ {split}");
    let head_w = label_width(&names).max(label_width(std::slice::from_ref(&corner)) * 0.92);
    // 列の幅は見出しの名前が切れない幅（数だけなら 64px）。名前が切れると、どの列か読めない
    const CELL_W: f32 = 64.0;
    let widths: Vec<f32> = x.cols.iter().map(|k| CELL_W.max(label_width(&[k.text(x.bucket)]) + 12.0)).collect();
    let total_w = CELL_W.max(label_width(&[total_word.to_string()]) + 12.0);
    let num = |d: Div, w: f32| d.w(u(w)).flex_none().px(u(6.)).text_right().nums().whitespace_nowrap();
    let total_cell =
        |v: Option<f64>| num(div(), total_w).h_full().flex().items_center().justify_end().bg(c(pal::SURFACE)).child(value_text(v, ratio));
    let row_head =
        |text: String| div().w(u(head_w)).flex_none().px(u(6.)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(text);
    // 見出しの行（左上は「行の列 ＼ 列の列」）
    let header = div()
        .flex()
        .h(u(28.))
        .items_center()
        .border_b_1()
        .border_color(c(pal::LINE))
        .text_size(u(fs::SM))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(pal::SUB))
        .child(row_head(corner).text_size(u(fs::XS)).text_color(c(pal::FAINT)).font_weight(FontWeight::NORMAL))
        .children(x.cols.iter().enumerate().map(|(j, k)| {
            let picked = k.is_value() && b.is_picked(&split, &k.text(None));
            let cell = num(div(), widths[j])
                .font_family(crate::theme::ui_font())
                .id(("xcol", p.id * 100 + j as u64))
                .h_full()
                .flex()
                .items_center()
                .justify_end()
                .overflow_hidden()
                .text_ellipsis()
                .when(picked, |d| d.text_color(c(pal::PICK_INK)).border_b_2().border_color(c(pal::PICK)))
                .when(faded(b, &split, k) && !picked, |d| d.opacity(0.5))
                .child(k.text(x.bucket));
            match toggle(&split, k) {
                Some(on) => cell
                    .cursor_pointer()
                    .hover(|s| s.bg(alpha(pal::ACC, 0.06)))
                    .tooltip(tip(format!("「{}」でボード全体を絞る（もう 1 度押すと外す）", k.text(None))))
                    .on_click(on),
                None => cell.tooltip(tip(k.text(x.bucket))),
            }
        }))
        .child(num(div(), total_w).h_full().flex().items_center().justify_end().bg(c(pal::SURFACE)).child(total_word));
    // 行はパネルの高さに合わせて伸びる（26〜44px）。表が短くても下に空きを残さず、升が大きくなって濃淡も読みやすい（v0.6.1 R6）。
    // 入りきらなければ、隠れた行があると言う（見出し・計の行・言葉の行を除いた高さで決める）
    let has_note = (x.rest_rows > 0 || x.rest_cols > 0) && !additive;
    let room = body_h - 28.0 - 28.0 - if has_note { 22.0 } else { 0.0 } - 10.0;
    let fit = super::panel::Rows::fit(x.rows.len(), room, 44.0, 24.0);
    let rh = fit.h;
    let body = div().flex().flex_col().children(x.rows.iter().enumerate().map(|(r, k)| {
        let picked = k.is_value() && b.is_picked(&group, &names[r]);
        let soft = faded(b, &group, k) && !picked;
        let head = row_head(names[r].clone())
            .id(("xrow", p.id * 1000 + r as u64))
            .h_full()
            .flex()
            .items_center()
            .text_color(c(if picked {
                pal::PICK_INK
            } else if soft || !k.is_value() {
                pal::FAINT
            } else {
                pal::TXT
            }))
            .when(picked, |d| d.font_weight(FontWeight::SEMIBOLD));
        let head = match toggle(&group, k) {
            Some(on) => head
                .cursor_pointer()
                .hover(|s| s.bg(alpha(pal::ACC, 0.06)))
                .tooltip(tip(format!("「{}」でボード全体を絞る（もう 1 度押すと外す）", names[r])))
                .on_click(on)
                .into_any_element(),
            None => head.into_any_element(),
        };
        div()
            .flex()
            .flex_none()
            .h(u(rh))
            .items_center()
            .text_size(u(fs::SM))
            .border_b_1()
            .border_color(c(pal::LINE2))
            .when(soft, |d| d.opacity(0.55))
            .child(head)
            .children(x.row(r).iter().enumerate().map(|(j, v)| {
                let h = heat(v.unwrap_or(0.0), max);
                num(div(), widths[j])
                    .id(("xcell", (p.id * 1000 + r as u64) * 100 + j as u64))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .bg(alpha(pal::DATA, h))
                    .text_color(c(crate::theme::ink_over(pal::DATA, h)))
                    .child(match v {
                        Some(0.0) | None => String::new(),
                        _ => value_text(*v, ratio),
                    })
                    .tooltip(tip(format!("{} × {}　{}{u_}", names[r], x.cols[j].text(x.bucket), value_text(*v, ratio))))
            }))
            .child(total_cell(x.row_total[r]))
    }));
    let foot = div()
        .flex()
        .h(u(28.))
        .items_center()
        .text_size(u(fs::SM))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(c(pal::SURFACE))
        .child(row_head(total_word.to_string()).text_color(c(pal::SUB)))
        .children(x.col_total.iter().zip(&widths).map(|(v, &w)| num(div(), w).child(value_text(*v, ratio))))
        .child(num(div(), total_w).child(value_text(x.total, ratio)));
    let mut note = vec![];
    if x.rest_rows > 0 && !additive {
        note.push(format!("{group} は上位 {} 種類（ほか {} 種類は省いた）", x.rows.len(), x.rest_rows));
    }
    if x.rest_cols > 0 && !additive {
        note.push(format!("{split} は上位 {} 種類（ほか {} 種類は省いた）", x.cols.len(), x.rest_cols));
    }
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(
            div().id(("xtable", p.id)).flex_1().min_h_0().overflow_x_scroll().child(
                div()
                    .flex()
                    .flex_col()
                    .h_full()
                    .min_w(u(head_w + widths.iter().sum::<f32>() + total_w))
                    .child(header)
                    .child(div().flex_1().min_h_0().child(fit.show(("xrows", p.id), body, p, panel_h, "行")))
                    .child(foot),
            ),
        )
        .when(!note.is_empty(), |d| d.child(div().pt(u(6.)).text_size(u(fs::XS)).text_color(c(pal::FAINT)).child(note.join(" · "))))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 色は値ごとに決まる: 表全体で多い順の n 番目は SERIES[n]（1 番目は藍）。絞って並びや顔ぶれが変わっても同じ色。
    /// 上位に入らない値は空いた色を使い、1 つのパネルの中で色が重ならない。「ほか」は灰。
    #[test]
    fn each_value_keeps_its_colour_whatever_the_order() {
        let order: Vec<(String, usize)> = ["A", "B", "C", "D", "E", "F", "G"].iter().map(|v| (v.to_string(), 1)).collect();
        let k = |v: &str| Key::Text(v.into());
        let all = inks(&[k("A"), k("B"), k("C")], &order);
        assert_eq!(all, vec![pal::DATA, pal::SERIES[1], pal::SERIES[2]]);
        // 絞って C が 1 番目・A が無くなっても、B と C の色はそのまま
        let narrowed = inks(&[k("C"), k("B"), Key::Rest(3)], &order);
        assert_eq!(narrowed, vec![pal::SERIES[2], pal::SERIES[1], pal::REST]);
        // 上位 6 に入らない G や表に無い値は、空いた色（A の藍から）を使い、重ならない
        let odd = inks(&[k("G"), k("B"), k("Z")], &order);
        assert_eq!(odd[1], pal::SERIES[1]);
        assert_eq!(odd[0], pal::DATA);
        assert_eq!(odd[2], pal::SERIES[2]);
        // 表全体の並びが分からない（数の列など）ときは、出た順に色を配る
        assert_eq!(inks(&[k("x"), k("y")], &[]), vec![pal::DATA, pal::SERIES[1]]);
    }

    /// 升の濃さは 0 で無色、最大で濃く、白い字が読める所まで。
    #[test]
    fn heat_grows_with_the_value() {
        assert_eq!(heat(0.0, 10.0), 0.0);
        assert!(heat(1.0, 10.0) < heat(5.0, 10.0));
        assert!(heat(10.0, 10.0) > 0.5 && heat(10.0, 10.0) <= 0.8);
    }

    /// 凡例は、狭いと折り返した行の数だけ高くなる（その分だけ中身の行を減らして数える）。
    #[test]
    fn legend_grows_when_it_wraps() {
        let keys: Vec<Key> = ["A1100", "A1050", "A8079", "A5052", "A3004"].iter().map(|k| Key::Text((*k).into())).collect();
        let wide = legend_h(&keys, None, 1200.0);
        let narrow = legend_h(&keys, None, 180.0);
        assert_eq!(wide, 26.0, "1 行なら 26px");
        assert!(narrow >= wide + 40.0, "{narrow}");
    }
}
