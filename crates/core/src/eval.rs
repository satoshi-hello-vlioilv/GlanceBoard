//! ボードの答え（パネルごとに、見せる数と字）。画面は裏の糸でこれを呼び、答えだけを描く。

use crate::board::{Board, Panel, View};
use crate::query::{self, Cond, Filter, Measure, Series};
use crate::table::{Data, Kind, Table};
use crate::time::Bucket;

/// 明細の表に出す行の上限（それより多いときは「ほか n 行」）。
pub const TABLE_LIMIT: usize = 200;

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

fn panel_out(t: &Table, b: &Board, p: &Panel, base: &[u32], prev: Option<&[u32]>, range: Option<(i64, i64)>) -> Out {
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
                let spark = match time {
                    Some(tc) => {
                        let span =
                            range.map(|(a, b)| b - a).or_else(|| query::time_span(t, Some(&rows), tc).map(|(a, b)| b - a)).unwrap_or(0);
                        let bucket = spark_bucket(span);
                        query::by_time(t, &rows, tc, &p.measure, Some(bucket))?.values.into_iter().map(|v| v.unwrap_or(0.0)).collect()
                    }
                    None => vec![],
                };
                Out::Kpi(Kpi { value, prev, spark, ratio })
            }
            View::Bar => {
                let g = p.group.as_deref().ok_or("項目の列を選んでください（組む窓の「項目」）")?;
                Out::Series { series: query::by_category(t, &rows, g, &p.measure, p.top)?, ratio }
            }
            View::Column | View::Line => {
                let tc = time.ok_or("このボードに日時の列がありません（ボードの設定で日時の列を選ぶと、推移を描けます）")?;
                let mut s = query::by_time(t, &rows, tc, &p.measure, p.bucket)?;
                // 期間を決めているときは、期間の頭から終わりまでを描く（端の空いた区切りも 0 で見せる）
                if let (Some((a, z)), Some(bk), true) = (range, s.bucket, p.measure.agg.additive()) {
                    s = pad(s, bk, a, z);
                }
                Out::Series { series: s, ratio }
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
    use crate::query::Key;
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
    // 項目ごとの横棒は、自分の列の絞り込みを外して数える（押した棒のほかも見え、続けて押せる。押した棒は画面が琥珀で示す）
    let mut own: std::collections::HashMap<&str, Vec<u32>> = std::collections::HashMap::new();
    for g in b.panels.iter().filter(|p| p.view == View::Bar).filter_map(|p| p.group.as_deref()) {
        if !own.contains_key(g) && slicers.iter().any(|f| f.column == g) {
            let mut f: Vec<Filter> = slicers.iter().filter(|f| f.column != g).cloned().collect();
            f.extend(period_filter(b, out.range));
            own.insert(g, query::select(t, &f).unwrap_or_default());
        }
    }
    out.panels = b
        .panels
        .iter()
        .map(|p| {
            let rows = p.group.as_deref().filter(|_| p.view == View::Bar).and_then(|g| own.get(g)).unwrap_or(&base);
            (p.id, panel_out(t, b, p, rows, prev_rows.as_deref(), out.range))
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

    #[test]
    fn a_yes_no_mean_is_a_ratio() {
        let t = crate::sample::table(1000, parse("2026-10-02 12:00").unwrap());
        assert!(is_ratio(&t, &Measure::of(Agg::Mean, "良品")));
        assert!(!is_ratio(&t, &Measure::of(Agg::Mean, "重量kg")));
    }
}
