//! ボードの答え（パネルごとに、見せる数と字）。画面は裏の糸でこれを呼び、答えだけを描く。

use crate::board::{Board, Panel, View};
use crate::query::{self, Axis, Cond, Cross, Filter, Key, Measure, Series};
use crate::table::{Data, Kind, Table};
use crate::time::Bucket;

/// 明細の表に出す行の上限（それより多いときは「ほか n 行」）。
pub const TABLE_LIMIT: usize = 200;
/// 色分けの色の数（人が色だけで見分けられるのは 6〜7 ほど。残りは灰の「ほか」にまとめる）。
pub const SPLIT_TOP: usize = 6;
/// クロス集計の列の数（横に読める数。残りは「ほか」）。
pub const CROSS_COLS: usize = 12;
/// スライサーに並べる値の数の上限（多い順。これより多い列は「＋ 絞る」の探す欄で）。
pub const SLICER_TOP: usize = 200;

/// 数字のパネルの答え。
#[derive(Clone, Debug, PartialEq)]
pub struct Kpi {
    pub value: Option<f64>,
    /// すぐ前の同じ長さの期間（期間を決めていないときは None）
    pub prev: Option<f64>,
    /// 小さな推移（期間の中を区切った値）
    pub spark: Vec<f64>,
    /// 割合として見せる（はい/いいえの列の平均）
    pub ratio: bool,
    /// 小さな推移の最後の点が途中まで（最新の日などがまだ途中）
    pub spark_partial: bool,
}

/// 明細の答え。
#[derive(Clone, Debug, PartialEq)]
pub struct Rows {
    pub columns: Vec<(String, Kind)>,
    pub cells: Vec<Vec<String>>,
    /// 絞った後の全部の行の数
    pub total: usize,
}

/// パネル 1 つの答え。
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Kpi(Kpi),
    Series {
        series: Series,
        ratio: bool,
    },
    /// 2 つの項目で数えた表（色分けの棒・線、クロス集計）
    Cross {
        cross: Cross,
        ratio: bool,
    },
    /// 散布図の点
    Points(query::Scatter),
    Rows(Rows),
    /// 描けない訳（列が無い・数え方が合わない など。直し方が分かる字で）
    Problem(String),
}

/// ボード全体の答え。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoardOut {
    /// データの最新の時刻（ボードの日時の列）
    pub latest: Option<i64>,
    pub range: Option<(i64, i64)>,
    /// 期間とスライサーで絞った行の数 / 表の全部の行の数
    pub rows: usize,
    pub total: usize,
    pub panels: Vec<(u64, Out)>,
    /// ボード全体の注意（スライサーの列が無い など）
    pub problems: Vec<String>,
}

fn period_filter(b: &Board, range: Option<(i64, i64)>) -> Option<Filter> {
    let (col, (from, to)) = (b.time_column.clone()?, range?);
    Some(Filter { column: col, cond: Cond::TimeRange { from: Some(from), to: Some(to) } })
}

/// 割合として見せる数え方か（はい/いいえの列の平均 = 「はい」の割合）。
pub fn is_ratio(t: &Table, m: &Measure) -> bool {
    m.agg == query::Agg::Mean && m.column.as_deref().and_then(|c| t.col(c)).is_some_and(|c| c.kind() == Kind::Bool)
}

/// セルの字（表）。
pub fn cell(t: &Table, col: usize, r: usize) -> String {
    let c = &t.columns[col];
    if c.is_null(r) {
        return String::new();
    }
    match &c.data {
        Data::Float(v) => v[r].map(crate::fmt::number).unwrap_or_default(),
        Data::Int(v) => v[r].map(|x| x.to_string()).unwrap_or_default(),
        _ => query::key_text(c, r),
    }
}

/// 最後の区切りが途中までなら、データの最新の時刻（Series::through）。
/// 最新の時刻がその区切りの頭ちょうど（日付だけの列など）なら、途中とはみなさない。
fn through(s: &Series, latest: Option<i64>) -> Option<i64> {
    through_of(s.bucket, s.keys.last(), latest)
}

fn through_of(bucket: Option<Bucket>, last: Option<&Key>, latest: Option<i64>) -> Option<i64> {
    let (bk, Some(Key::Time(last)), Some(l)) = (bucket?, last, latest) else { return None };
    (bk.floor(l) == *last && l > *last && l + 1 < bk.next(*last)).then_some(l)
}

struct Ctx<'a> {
    prev: Option<&'a [u32]>,
    range: Option<(i64, i64)>,
    latest: Option<i64>,
}

fn panel_out(t: &Table, b: &Board, p: &Panel, base: &[u32], cx: &Ctx) -> Out {
    let (prev, range) = (cx.prev, cx.range);
    let rows = match query::narrow(t, base, &p.filters) {
        Ok(r) => r,
        Err(e) => return Out::Problem(e),
    };
    let ratio = is_ratio(t, &p.measure);
    let time = b.time_column.as_deref();
    let r = (|| -> Result<Out, String> {
        Ok(match p.view {
            View::Kpi => {
                let value = query::measure(t, &rows, &p.measure)?;
                let prev = match prev {
                    Some(pr) => query::measure(t, &query::narrow(t, pr, &p.filters)?, &p.measure)?,
                    None => None,
                };
                let (spark, spark_partial) = match time {
                    Some(tc) => {
                        let span =
                            range.map(|(a, b)| b - a).or_else(|| query::time_span(t, Some(&rows), tc).map(|(a, b)| b - a)).unwrap_or(0);
                        let s = query::by_time(t, &rows, tc, &p.measure, Some(spark_bucket(span)))?;
                        let partial = through(&s, cx.latest).is_some();
                        (s.values.into_iter().map(|v| v.unwrap_or(0.0)).collect(), partial)
                    }
                    None => (vec![], false),
                };
                Out::Kpi(Kpi { value, prev, spark, ratio, spark_partial })
            }
            View::Bar => {
                let g = p.group.as_deref().ok_or("項目の列を選んでください（組む窓の「項目」）")?;
                match p.split.as_deref() {
                    Some(sp) => {
                        let (row, col) = (Axis::Cat { column: g, top: p.top }, Axis::Cat { column: sp, top: SPLIT_TOP });
                        Out::Cross { cross: query::crosstab(t, &rows, row, col, &p.measure)?, ratio }
                    }
                    None => Out::Series { series: query::by_category(t, &rows, g, &p.measure, p.top)?, ratio },
                }
            }
            View::Cross => {
                let g = p.group.as_deref().ok_or("行の項目を選んでください（組む欄の「行」）")?;
                let sp = p.split.as_deref().ok_or("列の項目を選んでください（組む欄の「列」）")?;
                let (row, col) = (Axis::of(t, g, p.top, p.bucket)?, Axis::of(t, sp, CROSS_COLS, p.bucket)?);
                let mut cross = query::crosstab(t, &rows, row, col, &p.measure)?;
                cross.through = through_of(cross.bucket, cross.rows.last(), cx.latest);
                Out::Cross { cross, ratio }
            }
            View::Column | View::Line if p.split.is_some() => {
                let tc = time.ok_or("このボードに日時の列がありません（ボードの設定で日時の列を選ぶと、推移を描けます）")?;
                // 期間を決めているときは、期間の頭からデータの最新の時刻の区切りまで（色分けの無い推移と同じ）
                let span = range.filter(|_| p.measure.agg.additive()).map(|(a, z)| (a, cx.latest.map_or(z, |l| z.min(l + 1))));
                let row = Axis::Time { column: tc, bucket: p.bucket, span };
                let col = Axis::Cat { column: p.split.as_deref().unwrap_or_default(), top: SPLIT_TOP };
                let mut cross = query::crosstab(t, &rows, row, col, &p.measure)?;
                cross.through = through_of(cross.bucket, cross.rows.last(), cx.latest);
                Out::Cross { cross, ratio }
            }
            View::Column | View::Line => {
                let tc = time.ok_or("このボードに日時の列がありません（ボードの設定で日時の列を選ぶと、推移を描けます）")?;
                let mut s = query::by_time(t, &rows, tc, &p.measure, p.bucket)?;
                // 期間を決めているときは、期間の頭から描く（端の空いた区切りも 0 で見せる）。
                // 終わりはデータの最新の時刻を含む区切りまで（まだ来ていない区切りを 0 と描かない）
                if let (Some((a, z)), Some(bk), true) = (range, s.bucket, p.measure.agg.additive()) {
                    s = pad(s, bk, a, cx.latest.map_or(z, |l| z.min(l + 1)));
                }
                s.through = through(&s, cx.latest);
                Out::Series { series: s, ratio }
            }
            View::Scatter => {
                let x = p.x.as_deref().ok_or("横の列を選んでください（組む欄の「横」）")?;
                let y = p.measure.column.as_deref().ok_or("縦の列を選んでください（組む欄の「縦」）")?;
                Out::Points(query::scatter(t, &rows, x, y, p.split.as_deref().map(|s| (s, SPLIT_TOP)), query::SCATTER_MAX)?)
            }
            View::Slicer => {
                let g = p.group.as_deref().ok_or("絞る項目の列を選んでください（組む欄の「項目」）")?;
                Out::Series { series: query::by_category(t, &rows, g, &Measure::count(), SLICER_TOP)?, ratio: false }
            }
            View::Table => {
                let names: Vec<String> =
                    if p.columns.is_empty() { t.columns.iter().take(8).map(|c| c.name.clone()).collect() } else { p.columns.clone() };
                let idx: Vec<usize> =
                    names.iter().map(|n| t.index(n).ok_or(format!("列「{n}」が表にありません"))).collect::<Result<_, _>>()?;
                let order = time.map(|tc| (tc, true));
                let pick = query::sorted_rows(t, &rows, order, TABLE_LIMIT);
                let cells = pick.iter().map(|&r| idx.iter().map(|&c| cell(t, c, r as usize)).collect()).collect();
                Out::Rows(Rows {
                    columns: idx.iter().map(|&i| (t.columns[i].name.clone(), t.columns[i].kind())).collect(),
                    cells,
                    total: rows.len(),
                })
            }
        })
    })();
    r.unwrap_or_else(Out::Problem)
}

/// 小さな推移の区切り（期間の長さから、点が 12〜40 ほど）。
fn spark_bucket(span: i64) -> Bucket {
    use crate::time::DAY;
    match span {
        s if s <= 2 * DAY => Bucket::Hour,
        s if s <= 40 * DAY => Bucket::Day,
        s if s <= 300 * DAY => Bucket::Week,
        _ => Bucket::Month,
    }
}

/// 期間の頭から終わりまで、空いた区切りを 0 で足す。
fn pad(s: Series, b: Bucket, from: i64, to: i64) -> Series {
    let have: std::collections::HashMap<i64, Option<f64>> =
        s.keys.iter().zip(&s.values).filter_map(|(k, v)| if let Key::Time(t) = k { Some((*t, *v)) } else { None }).collect();
    let mut out = Series { bucket: Some(b), ..Default::default() };
    let mut k = b.floor(from);
    let mut guard = 0;
    while k < to && guard < 5000 {
        out.keys.push(Key::Time(k));
        out.values.push(have.get(&k).copied().unwrap_or(Some(0.0)));
        k = b.next(k);
        guard += 1;
    }
    out
}

/// パネルが項目として描く列（ボード全体の絞り込みのうち、これらの列の物はそのパネルでは外す）。
pub fn own_columns(p: &Panel) -> Vec<&str> {
    let mut v: Vec<&str> = match p.view {
        View::Bar | View::Cross => p.group.iter().chain(&p.split).map(String::as_str).collect(),
        View::Slicer => p.group.iter().map(String::as_str).collect(),
        View::Column | View::Line | View::Scatter => p.split.iter().map(String::as_str).collect(),
        View::Kpi | View::Table => vec![],
    };
    v.sort_unstable();
    v.dedup();
    v
}

/// ボードを数える。
pub fn eval(t: &Table, b: &Board) -> BoardOut {
    let mut out = BoardOut { total: t.rows, ..Default::default() };
    // 日時の列が無くなっていたら（ファイルの列が変わった）、期間を使わずに知らせる
    let time_ok = b.time_column.as_deref().is_none_or(|c| t.col(c).is_some_and(|c| c.kind() == Kind::Time));
    if !time_ok {
        out.problems
            .push(format!("日時の列「{}」が表にありません。ボードの設定で選び直してください", b.time_column.clone().unwrap_or_default()));
    }
    out.latest = if time_ok { b.time_column.as_deref().and_then(|c| query::time_span(t, None, c)).map(|(_, z)| z) } else { None };
    out.range = if time_ok { b.period.range(out.latest) } else { None };
    // スライサーのうち、列が無い物は外して知らせる
    let mut slicers = vec![];
    for f in &b.slicers {
        if t.col(&f.column).is_some() {
            slicers.push(f.clone());
        } else {
            out.problems.push(format!("絞り込み「{}」の列が表にないので、使っていません", f.label()));
        }
    }
    let mut cur = slicers.clone();
    cur.extend(period_filter(b, out.range));
    let base = query::select(t, &cur).unwrap_or_default();
    let prev_rows = if time_ok {
        b.period.previous(out.latest).map(|pr| {
            let mut f = slicers.clone();
            f.extend(period_filter(b, Some(pr)));
            query::select(t, &f).unwrap_or_default()
        })
    } else {
        None
    };
    out.rows = base.len();
    // 項目で分けるパネルは、自分の項目の列の絞り込みを外して数える（押した項目のほかも見え、続けて押せる。押した物は画面が琥珀で示す）
    let mut own: std::collections::HashMap<Vec<&str>, Vec<u32>> = std::collections::HashMap::new();
    for cols in b.on_page(b.page).map(own_columns) {
        if !own.contains_key(&cols) && slicers.iter().any(|f| cols.contains(&f.column.as_str())) {
            let mut f: Vec<Filter> = slicers.iter().filter(|f| !cols.contains(&f.column.as_str())).cloned().collect();
            f.extend(period_filter(b, out.range));
            own.insert(cols, query::select(t, &f).unwrap_or_default());
        }
    }
    // 数えるのは見ているページのパネルだけ（ページを増やしても遅くならない）
    out.panels = b
        .on_page(b.page)
        .map(|p| {
            let rows = own.get(&own_columns(p)).unwrap_or(&base);
            let cx = Ctx { prev: prev_rows.as_deref(), range: out.range, latest: out.latest };
            (p.id, panel_out(t, b, p, rows, &cx))
        })
        .collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Period, SourceRef};
    use crate::query::Agg;
    use crate::time::parse;

    fn board(t: &Table) -> Board {
        let mut b =
            crate::suggest::auto_board(&SourceRef { path: "見本.sqlite3".into(), table: t.name.clone() }, t, &crate::profile::profile(t));
        b.period = Period::Last { days: 30 };
        b
    }

    #[test]
    fn every_suggested_panel_has_an_answer() {
        let t = crate::sample::table(3000, parse("2026-10-02 12:00").unwrap());
        let b = board(&t);
        let o = eval(&t, &b);
        assert!(o.problems.is_empty(), "{:?}", o.problems);
        assert_eq!(o.total, 3000);
        assert!(o.rows > 0 && o.rows < 3000, "直近 30 日で絞る");
        for (id, out) in &o.panels {
            assert!(!matches!(out, Out::Problem(_)), "パネル {id}: {out:?}");
        }
        // 件数の数字は絞った行の数と同じ・前の期間もある
        let Some((_, Out::Kpi(k))) = o.panels.iter().find(|(id, _)| b.panel(*id).unwrap().measure == Measure::count()) else { panic!() };
        assert_eq!(k.value, Some(o.rows as f64));
        assert!(k.prev.is_some() && !k.spark.is_empty());
        // 推移の縦棒は期間の 30 日をすべて描く
        let col = b.panels.iter().find(|p| p.view == View::Column).unwrap();
        let Some((_, Out::Series { series, .. })) = o.panels.iter().find(|(id, _)| *id == col.id) else { panic!() };
        assert_eq!(series.keys.len(), 30);
        // 最新の日（10/02）は 12:00 までなので、途中と分かる
        assert_eq!(series.through, o.latest);
        assert!(k.spark_partial);
    }

    #[test]
    fn slicers_narrow_every_panel_and_missing_columns_are_reported() {
        let t = crate::sample::table(2000, parse("2026-10-02 12:00").unwrap());
        let mut b = board(&t);
        let all = eval(&t, &b).rows;
        b.toggle_value("設備", "CR1");
        let o = eval(&t, &b);
        assert!(o.rows < all && o.rows > 0);
        // 設備ごとの横棒は、ほかの設備も見える（自分の列の絞り込みを外す）
        let bar = b.panels.iter().find(|p| p.group.as_deref() == Some("設備")).unwrap();
        let Some((_, Out::Series { series, .. })) = o.panels.iter().find(|(id, _)| *id == bar.id) else { panic!() };
        assert!(series.keys.len() > 1);
        b.slicers.push(Filter::is_in("消えた列", vec!["x".into()]));
        let o2 = eval(&t, &b);
        assert_eq!(o2.rows, o.rows, "列の無い絞り込みは使わない");
        assert_eq!(o2.problems.len(), 1);
        // 数え方が合わないパネルは、そのパネルだけ訳を出す
        b.panels[0].measure = Measure::of(Agg::Sum, "設備");
        let o3 = eval(&t, &b);
        assert!(matches!(&o3.panels[0].1, Out::Problem(s) if s.contains("設備")));
        assert!(!matches!(&o3.panels[1].1, Out::Problem(_)));
    }

    /// 推移は、データの最新の時刻を含む区切りで終える。その先の、まだ来ていない区切りを 0 として描かない
    /// （0 へ落ちる線は「止まった」と読まれる）。
    #[test]
    fn trends_end_at_the_latest_data() {
        let t = crate::sample::table(3000, parse("2026-10-02 12:00").unwrap());
        for days in [1, 7, 30] {
            let mut b = board(&t);
            b.period = Period::Last { days };
            let o = eval(&t, &b);
            let latest = o.latest.unwrap();
            for p in b.panels.iter().filter(|p| matches!(p.view, View::Column | View::Line)) {
                let Some((_, Out::Series { series, .. })) = o.panels.iter().find(|(id, _)| *id == p.id) else { panic!() };
                let Some(crate::query::Key::Time(last)) = series.keys.last() else { panic!() };
                let bk = series.bucket.unwrap();
                assert!(
                    *last <= latest && latest < bk.next(*last),
                    "直近 {days} 日: 最後の区切り {} が最新 {} を含まない",
                    crate::time::format(*last),
                    crate::time::format(latest)
                );
            }
        }
    }

    #[test]
    fn a_yes_no_mean_is_a_ratio() {
        let t = crate::sample::table(1000, parse("2026-10-02 12:00").unwrap());
        assert!(is_ratio(&t, &Measure::of(Agg::Mean, "良品")));
        assert!(!is_ratio(&t, &Measure::of(Agg::Mean, "重量kg")));
    }

    /// 色分け・クロス集計は 2 つの項目で数え、項目の列の絞り込みはそのパネルでは外す（ほかの値も見えて、続けて押せる）。
    #[test]
    fn scatter_and_slicer_keep_their_own_column_open() {
        let t = crate::sample::table(2000, parse("2026-12-18 12:00").unwrap());
        let mut b = board(&t);
        let mut sc = Panel::new(b.next_panel_id(), View::Scatter, Measure::of(Agg::Mean, "重量kg"));
        (sc.x, sc.split) = (Some("板厚mm".into()), Some("合金".into()));
        b.panels.push(sc);
        let mut sl = Panel::new(b.next_panel_id(), View::Slicer, Measure::count());
        sl.group = Some("設備".into());
        b.panels.push(sl);
        b.toggle_value("設備", "CR1");
        b.toggle_value("合金", "A5052");
        let o = eval(&t, &b);
        let get = |v: View| &o.panels.iter().find(|(id, _)| b.panel(*id).unwrap().view == v).unwrap().1;
        // スライサーは設備で絞らない（ほかの設備も並ぶ）が、合金では絞る
        let Out::Series { series: s, .. } = get(View::Slicer) else { panic!("スライサーが描けない") };
        assert_eq!(s.keys.len(), 8, "8 つの設備がすべて並ぶ");
        // 散布図は合金（色分け）で絞らないので、色は 5 つ。設備では絞る
        let Out::Points(p) = get(View::Scatter) else { panic!("散布図が描けない: {:?}", get(View::Scatter)) };
        assert_eq!(p.keys.len(), 5);
        assert!(p.points > 0 && p.points < o.rows * 6, "設備で絞った行だけ");
        assert!(p.fit.is_some_and(|f| f.r > 0.3), "見本は厚いほど重い");
    }

    #[test]
    fn split_panels_count_by_two_columns() {
        let t = crate::sample::table(3000, parse("2026-10-02 12:00").unwrap());
        let mut b = board(&t);
        let bar = b.panels.iter().position(|p| p.view == View::Bar && p.group.as_deref() == Some("設備")).unwrap();
        b.panels[bar].split = Some("工程".into());
        let col = b.panels.iter().position(|p| p.view == View::Column).unwrap();
        b.panels[col].split = Some("設備".into());
        let mut x = Panel::new(b.next_panel_id(), View::Cross, Measure::count());
        (x.group, x.split) = (Some("設備".into()), Some("工程".into()));
        b.panels.push(x.clone());
        b.settle();
        b.toggle_value("工程", "焼鈍");
        let o = eval(&t, &b);
        assert!(o.rows > 0);
        let find = |id: u64| o.panels.iter().find(|(i, _)| *i == id).map(|(_, o)| o).unwrap();
        let Out::Cross { cross: c, .. } = find(b.panels[bar].id) else { panic!("{:?}", find(b.panels[bar].id)) };
        assert!(c.cols.len() > 1, "工程の絞り込みは、工程で色分けしたパネルでは外す");
        assert_eq!(c.cols.iter().filter(|k| k.is_value()).count(), c.cols.len().min(SPLIT_TOP));
        let Out::Cross { cross: c, .. } = find(b.panels[col].id) else { panic!() };
        assert_eq!(c.rows.len(), 30, "推移の色分けも期間の 30 日をすべて");
        assert_eq!(c.through, o.latest);
        let sum: f64 = c.cells.iter().flatten().sum();
        assert_eq!(sum, o.rows as f64, "設備の色分けは、工程で絞った行をすべて数える");
        let Out::Cross { cross: c, .. } = find(x.id) else { panic!() };
        assert!(c.total.unwrap() > o.rows as f64, "クロス集計も工程の絞り込みを外す");
        assert!(c.rows.len() > 1 && c.cols.len() > 1);
        assert_eq!(own_columns(&x), vec!["工程", "設備"]);
        assert!(b.panels[bar].title().contains("工程別"));
    }

    /// 数えるのは見ているページのパネルだけ（ページを増やしても遅くならない）。
    #[test]
    fn only_the_shown_page_is_counted() {
        let t = crate::sample::table(1000, parse("2026-10-02 12:00").unwrap());
        let mut b = board(&t);
        let all = b.panels.len();
        b.add_page();
        let moved = b.panels[0].id;
        b.move_to_page(moved, 1);
        b.settle();
        let o = eval(&t, &b);
        assert_eq!(o.panels.iter().map(|(id, _)| *id).collect::<Vec<_>>(), vec![moved]);
        b.page = 0;
        let o = eval(&t, &b);
        assert_eq!(o.panels.len(), all - 1);
        assert!(o.panels.iter().all(|(id, _)| *id != moved));
    }
}
