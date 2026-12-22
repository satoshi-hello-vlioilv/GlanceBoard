//! 表の形から、最初のボードを組む（開いたらすぐに何かが見える。白紙から作らせない）。
//!
//! 並びは「全体 → 内訳 → 推移 → 明細」（上から粗く、下へ細かく）。
//! - 上の段: 数字（件数・主な数の合計・はい/いいえの割合）
//! - 次の段: 項目ごとの横棒（種類の少ない、意味のありそうな列から）と、件数の推移
//! - 下の段: 明細（新しい順）

use crate::board::{Board, Panel, Period, SourceRef, View};
use crate::profile::ColumnStat;
use crate::query::{Agg, Measure};
use crate::table::{Kind, Table};
use crate::time::DAY;

/// 日時の列のうち、ボードの時の軸に向く物（名前に「開始」「日時」「日付」…があれば先）。
pub fn time_column(stats: &[ColumnStat]) -> Option<String> {
    let rank = |n: &str| {
        let l = n.to_lowercase();
        let hints = ["開始", "日時", "日付", "date", "time", "時刻", "start", "created"];
        hints.iter().position(|h| l.contains(h)).unwrap_or(hints.len())
    };
    stats.iter().filter(|s| s.kind == Kind::Time && s.nulls < usize::MAX).min_by_key(|s| (rank(&s.name), s.nulls)).map(|s| s.name.clone())
}

/// 数える数の列の候補（番号らしい列・ほぼ空の列は外す）。
/// 量らしい列（足して意味のある物）を前へ、寸法・率らしい列（足しても意味のない物）を後ろへ。ほかは表の左から。
fn numbers(stats: &[ColumnStat], rows: usize) -> Vec<&ColumnStat> {
    let mut v: Vec<&ColumnStat> =
        stats.iter().filter(|s| s.kind.is_numeric() && !s.identifier && s.nulls * 2 < rows.max(1) && s.min != s.max).collect();
    v.sort_by_key(|s| measure_rank(&s.name));
    v
}

/// 数の列の名前から、合計に向くかの順位（0: 量らしい、1: 分からない、2: 寸法・率らしい）。
pub fn measure_rank(name: &str) -> u8 {
    let l = name.to_lowercase();
    const AMOUNT: [&str; 16] =
        ["重量", "数量", "個数", "本数", "枚数", "金額", "売上", "出来高", "生産", "量", "kg", "qty", "amount", "weight", "count", "sales"];
    const SIZE: [&str; 15] = ["mm", "幅", "厚", "長さ", "径", "温度", "速度", "率", "%", "℃", "rate", "temp", "width", "length", "ratio"];
    if AMOUNT.iter().any(|h| l.contains(h)) {
        0
    } else if SIZE.iter().any(|h| l.contains(h)) {
        2
    } else {
        1
    }
}

/// 項目として分ける列の候補（種類の少ない順を少し優先しつつ、表の左の列から）。
fn categories(stats: &[ColumnStat]) -> Vec<&ColumnStat> {
    let mut v: Vec<&ColumnStat> =
        stats.iter().filter(|s| s.categorical && !s.identifier && matches!(s.kind, Kind::Text | Kind::Int)).collect();
    // 2 種類だけの列（はい/いいえに近い）は横棒より数字に向くので後ろへ
    v.sort_by_key(|s| s.distinct <= 2);
    v
}

/// 最初のボードを組む。
pub fn auto_board(source: &SourceRef, t: &Table, stats: &[ColumnStat]) -> Board {
    let time = time_column(stats);
    let mut panels: Vec<Panel> = vec![];
    fn add(panels: &mut Vec<Panel>, view: View, measure: Measure) -> &mut Panel {
        panels.push(Panel::new(panels.len() as u64 + 1, view, measure));
        panels.last_mut().expect("今入れた")
    }

    // 上の段: 数字（多くて 4 つ = 12 列を 3 ずつ）
    add(&mut panels, View::Kpi, Measure::count());
    let nums = numbers(stats, t.rows);
    if let Some(n) = nums.first() {
        add(&mut panels, View::Kpi, Measure::of(Agg::Sum, &n.name));
    }
    if let Some(b) = stats.iter().find(|s| s.kind == Kind::Bool) {
        add(&mut panels, View::Kpi, Measure::of(Agg::Mean, &b.name)).title = format!("{}の割合", b.name);
    }
    if let Some(n) = nums.get(1) {
        add(&mut panels, View::Kpi, Measure::of(Agg::Mean, &n.name));
    }
    if let Some(id) = stats.iter().find(|s| s.identifier && s.kind == Kind::Text)
        && panels.len() < 4
    {
        add(&mut panels, View::Kpi, Measure::of(Agg::Distinct, &id.name));
    }
    // 数字の段を 12 列にちょうど並べる
    let k = panels.len() as u8;
    for p in panels.iter_mut() {
        p.size.w = 12 / k.max(1);
    }

    // 次の段: 推移と、項目ごとの横棒
    let cats = categories(stats);
    let main = nums.first().map(|n| Measure::of(Agg::Sum, &n.name)).unwrap_or_else(Measure::count);
    if time.is_some() {
        add(&mut panels, View::Column, Measure::count());
    }
    let mut bars = cats.iter().take(if time.is_some() { 3 } else { 4 });
    if let Some(c) = bars.next() {
        add(&mut panels, View::Bar, Measure::count()).group = Some(c.name.clone());
    }
    for c in bars {
        add(&mut panels, View::Bar, main.clone()).group = Some(c.name.clone());
    }
    if time.is_some() && main.column.is_some() {
        add(&mut panels, View::Line, main.clone());
    }

    // 下の段: 明細
    add(&mut panels, View::Table, Measure::count());

    // 1 段に収まるよう、横棒と推移の幅を詰める（升の右に穴を残さない）
    fit_rows(&mut panels);

    let span = time.as_deref().and_then(|c| crate::query::time_span(t, None, c));
    let period = match span {
        Some((a, z)) if z - a > 30 * DAY => Period::Last { days: 30 },
        _ => Period::All,
    };
    let mut b = Board {
        id: board_id(source),
        name: source.label(),
        source: source.clone(),
        links: vec![],
        time_column: time,
        period,
        slicers: vec![],
        panels,
        pages: vec![],
        page: 0,
        scroll: false,
    };
    b.settle();
    fit_bars(&mut b, stats);
    // 1 画面に収める（段の高さを画面に合わせる）のが基本なので、横棒のほかは読める低さまで詰める。
    // 明細は数行が見えれば足りる（続きは中で送る）
    for p in b.panels.iter_mut() {
        let h = match p.view {
            View::Kpi => View::Kpi.min_size().1,
            View::Column | View::Line | View::Table => FIT_CHART_ROWS,
            _ => continue,
        };
        if let Some(r) = p.at.as_mut() {
            r.h = h;
        }
    }
    b.settle();
    even_rows(&mut b);
    b
}

/// 横に並ぶパネル（同じ段で始まる物）の高さを、その中でいちばん高い物にそろえる。
/// 高さがまちまちだと下に空きが残り、次の段のパネルの頭もそろわない（揃いが崩れると、まとまりが読めない。v0.9.0 V3）。
fn even_rows(b: &mut Board) {
    for _ in 0..8 {
        let rects = b.rects();
        let mut changed = false;
        for (i, r) in rects.iter().enumerate() {
            let top = rects.iter().filter(|o| o.y == r.y).map(|o| o.h).max().unwrap_or(r.h);
            if top != r.h
                && let Some(at) = b.panels[i].at.as_mut()
            {
                at.h = top;
                changed = true;
            }
        }
        if !changed {
            break;
        }
        b.settle();
    }
}

/// 自動で組むボードの推移・明細の高さ（段）。
const FIT_CHART_ROWS: u16 = 8;
/// 自動で組むボードの段の数の目安（1728×1152 の画面で、升の見えている高さ ≈ 950px に 1 段 26px 以上で収まる）。
pub const FIT_DEPTH: u16 = 36;

/// 横棒のパネルを、棒の本数に合う高さにする（4 種類しかないのに大きな空きを残さない）。
fn fit_bars(b: &mut Board, stats: &[ColumnStat]) {
    for p in b.panels.iter_mut().filter(|p| p.view == View::Bar) {
        let Some(h) = bar_rows(p, stats) else { continue };
        if let Some(r) = p.at.as_mut() {
            r.h = h;
        }
    }
    b.settle();
}

/// 1 画面に収めるときの、表の中身から決まる下限（段）。横棒は棒が全部見える高さより低くしない
/// （収めるために項目を隠さない。推移など描き縮めるだけの物から低くする）。
/// keep: 人が今動かした・大きさを変えたパネル。その高さは変えない（伸ばした分を、収めるために黙って戻さない。
/// 低くするのはほかのパネル。v0.10.0 の 9 回目の評価）。
pub fn fit_floor(stats: &[ColumnStat], keep: Option<u64>) -> impl Fn(&Panel) -> u16 + '_ {
    // 収めた後の段の高さは下限（FIT_MIN）近くなので、その高さで数える
    move |p| if Some(p.id) == keep { u16::MAX } else { content_rows(p, stats, crate::layout::FIT_MIN).unwrap_or(0) }
}

/// 行の並ぶ見せ方（横棒・クロス集計・スライサー）が、行を全部見せる高さ（段）。ほかは None。
/// row_px: 1 段の高さ（px）。
pub fn content_rows(p: &Panel, stats: &[ColumnStat], row_px: f32) -> Option<u16> {
    let n = p.group.as_deref().and_then(|g| stats.iter().find(|s| s.name == g)).map(|s| s.distinct)?;
    // 見出し 52px・上下の余白 32px・隙間 14px と、見せ方ごとの 1 行の高さと、行の外の物（見出しの行・計の行など）
    let (row, extra, lines) = match p.view {
        // 1 行は、詰めて全部を見せるときの高さ（横棒 17px・クロス集計 24px・スライサー 19px。panel::Rows）
        View::Bar => (17.0, 0.0, n.min(p.top) + usize::from(n > p.top)),
        View::Cross => (24.0, 66.0, n.min(p.top)),
        View::Slicer => (19.0, 26.0, n.min(p.top)),
        _ => return None,
    };
    let px = 98.0 + extra + lines as f32 * row;
    Some(((px / row_px).ceil() as u16).max(p.view.min_size().1))
}

/// 1 画面に収めるとき、段をどこまで高くしてよいか（px）。パネルが少ないページで、中身より大きく伸ばさない
/// （横棒・クロス集計・スライサーは中身の高さまで、数字は 1.25 倍まで。図はほかの上限 FIT_MAX まで）。
/// 伸ばしすぎると、中身の下に大きな空きができ、棒が縦長になる（v0.11.0 の評価）。下に残る空きは升の空き（引いて足せる所）として見せる。
pub fn stretch_cap<'a>(panels: impl Iterator<Item = (&'a Panel, crate::layout::Rect)>, stats: &[ColumnStat]) -> f32 {
    use crate::layout::{FIT_MAX, ROW_PX};
    panels
        .filter_map(|(p, r)| {
            let px = match p.view {
                View::Kpi => p.view.min_size().1 as f32 * ROW_PX * 1.25,
                _ => content_rows(p, stats, 1.0)? as f32,
            };
            Some(px / r.h.max(1) as f32)
        })
        .fold(FIT_MAX, f32::min)
        .max(ROW_PX)
}

/// 横棒のパネルが、棒の本数（＋「ほか」）をちょうど見せる高さ（段）。項目の列の種類の数が分からなければ None。
pub fn bar_rows(p: &Panel, stats: &[ColumnStat]) -> Option<u16> {
    let n = p.group.as_deref().and_then(|g| stats.iter().find(|s| s.name == g)).map(|s| s.distinct)?;
    let lines = n.min(p.top) + usize::from(n > p.top);
    // 見出し 52px・上下の余白 32px・隙間 14px と、1 本 23px
    let px = 98.0 + lines as f32 * 23.0;
    Some(((px / crate::layout::ROW_PX).ceil() as u16).max(View::Bar.min_size().1))
}

/// 升の右に穴が残る所は、その左のパネルを穴の端まで広げる（並べ直して、穴が無くなるまで）。
fn fit_rows(panels: &mut [Panel]) {
    for _ in 0..panels.len() * 12 {
        let cells = crate::board::flow(&panels.iter().map(|p| p.size).collect::<Vec<_>>(), 12);
        let busy = |x: u8, y: u16| cells.iter().any(|c| c.x <= x && x < c.x + c.w && c.y <= y && y < c.y + c.h as u16);
        // 右隣の 1 列が、そのパネルの高さぶん全部空いている物
        let grow = cells.iter().position(|c| c.x + c.w < 12 && (c.y..c.y + c.h as u16).all(|y| !busy(c.x + c.w, y)));
        match grow {
            Some(i) => panels[i].size.w += 1,
            None => return,
        }
    }
}

/// ボードの名前の元（ファイルと表から決まる。同じ物を開き直したら、同じボードに戻る）。
pub fn board_id(s: &SourceRef) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    format!("{:016x}", h.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_come_before_sizes() {
        assert_eq!(measure_rank("重量kg"), 0);
        assert_eq!(measure_rank("板厚mm"), 2);
        assert_eq!(measure_rank("Weight"), 0);
        assert_eq!(measure_rank("点数"), 1);
    }
    use crate::time::parse;

    fn board(n: usize) -> (Table, Board) {
        let t = crate::sample::table(n, parse("2026-10-02 12:00").unwrap());
        let b = auto_board(&SourceRef { path: "見本.sqlite3".into(), table: t.name.clone() }, &t, &crate::profile::profile(&t));
        (t, b)
    }

    #[test]
    fn the_sample_gets_a_full_board() {
        let (_, b) = board(3000);
        assert_eq!(b.time_column.as_deref(), Some("開始日時"));
        assert_eq!(b.period, Period::Last { days: 30 });
        let views: Vec<View> = b.panels.iter().map(|p| p.view).collect();
        assert_eq!(views.iter().filter(|v| **v == View::Kpi).count(), 4, "{views:?}");
        assert!(views.contains(&View::Bar) && views.contains(&View::Column) && views.last() == Some(&View::Table));
        assert!(b.panels.iter().any(|p| p.group.as_deref() == Some("設備")));
        assert!(b.panels.iter().any(|p| p.title() == "良品の割合"));
        // どの段も 12 列ちょうど（右に穴が無い）
        let cells = crate::board::flow(&b.panels.iter().map(|p| p.size).collect::<Vec<_>>(), 12);
        let bottom = cells.iter().map(|c| c.y + c.h as u16).max().unwrap();
        for y in 0..bottom {
            let used: u8 = cells.iter().filter(|c| c.y <= y && y < c.y + c.h as u16).map(|c| c.w).sum();
            assert_eq!(used, 12, "段 {y}: {cells:?}");
        }
        // 横棒は棒の本数に合う高さ（種類の少ない列ほど低い）
        let h = |g: &str| b.panels.iter().find(|p| p.group.as_deref() == Some(g)).and_then(|p| p.at).unwrap().h;
        assert!(h("工程") < h("設備"), "工程 {} 段・設備 {} 段", h("工程"), h("設備"));
        // 開き直しても同じ名前
        assert_eq!(b.id, board(10).1.id);
        // 空きが無い（横に並ぶパネルの高さがそろい、次の段の頭もそろう）
        assert_eq!(crate::layout::holes(&b.rects()), 0, "{:?}", b.rects());
        // 1 画面に収める目安の段の数に入る（収めても字が読める高さ）
        let depth = crate::layout::depth(&b.rects());
        assert!(depth <= FIT_DEPTH, "段の数 {depth}: {:?}", b.rects());
        assert!(crate::layout::fit_row(950.0, depth).is_some_and(|r| r >= 26.0));
    }

    #[test]
    fn a_table_without_time_still_gets_a_board() {
        use crate::table::{Column, Data};
        let t = Table::new(
            "設備マスタ",
            vec![
                Column::new("設備", Data::Text { dict: vec!["A".into(), "B".into(), "C".into()], codes: vec![0, 1, 2, 0] }),
                Column::new("能力t", Data::Float(vec![Some(1.0), Some(2.0), Some(3.0), Some(4.0)])),
            ],
        );
        let b = auto_board(&SourceRef { path: "m.sqlite3".into(), table: "設備マスタ".into() }, &t, &crate::profile::profile(&t));
        assert_eq!(b.time_column, None);
        assert_eq!(b.period, Period::All);
        assert!(b.panels.iter().all(|p| !p.view.needs_time()));
        let o = crate::eval::eval(&t, &b);
        assert!(o.panels.iter().all(|(_, o)| !matches!(o, crate::eval::Out::Problem(_))), "{o:?}");
    }
}
