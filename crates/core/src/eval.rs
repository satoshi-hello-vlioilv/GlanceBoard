//! ボードの答え（パネルごとに、見せる数と字）。画面は裏の糸でこれを呼び、答えだけを描く。

use crate::board::{Accum, Board, Layer, Panel, Side, View};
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
    /// 分布（区切りごとの行の数）
    Hist(query::Hist),
    /// ガントチャートの棒
    Gantt(crate::gantt::Gantt),
    /// 複合グラフ（棒と線）
    Combo(Combo),
    Rows(Rows),
    /// 描けない訳（列が無い・数え方が合わない など。直し方が分かる字で）
    Problem(String),
}

/// 複合グラフの答え。棒も線も、同じ横の並び（keys）にそろえてある。
#[derive(Clone, Debug, PartialEq)]
pub struct Combo {
    /// 横の並び（時の区切り、または項目。項目なら棒の合計の多い順で、最後が「ほか」のこともある）
    pub keys: Vec<Key>,
    pub bucket: Option<Bucket>,
    /// 最後の区切りが途中まで（Series::through と同じ）
    pub through: Option<i64>,
    /// 横に並べきれなかった項目の数
    pub rest: usize,
    /// 棒の色分けの値（色分けが無ければ空）
    pub parts: Vec<Key>,
    /// 棒の値（色分けの値ごと。無ければ 1 つ）。積み上げる
    pub bars: Vec<Vec<Option<f64>>>,
    pub bar_ratio: bool,
    pub lines: Vec<ComboLine>,
}

/// 複合グラフの線 1 本。
#[derive(Clone, Debug, PartialEq)]
pub struct ComboLine {
    pub name: String,
    pub values: Vec<Option<f64>>,
    pub ratio: bool,
    /// 右の目盛りで読む
    pub right: bool,
}

/// 数え方の単位の仲間（件数どうし・同じ列どうしは同じ単位）。
fn unit_of(m: &Measure) -> Option<&str> {
    match m.agg {
        query::Agg::Count | query::Agg::Distinct => Some("件"),
        _ => m.column.as_deref(),
    }
}

/// 線の値を積む（累計・累積比率）。足せない数え方では積めない。
fn accumulate(values: Vec<Option<f64>>, l: &Layer) -> Result<Vec<Option<f64>>, String> {
    if l.accum == Accum::None {
        return Ok(values);
    }
    if !l.measure.agg.additive() {
        return Err(format!("{}は件数・合計の線で使えます（{}は足し上げられません）", l.accum.label(), l.measure.agg.label()));
    }
    let mut run = 0.0;
    let running: Vec<f64> = values
        .iter()
        .map(|v| {
            run += v.unwrap_or(0.0);
            run
        })
        .collect();
    Ok(match l.accum {
        Accum::Share if run != 0.0 => running.into_iter().map(|x| Some(x / run)).collect(),
        Accum::Share => vec![None; running.len()],
        _ => running.into_iter().map(Some).collect(),
    })
}

/// 線を左右どちらの目盛りで読むか。自動なら、棒と同じ単位で、桁も近い（5 倍の内）なら左、ほかは右。
fn right_side(l: &Layer, line: &[Option<f64>], ratio: bool, bar: &Measure, bar_ratio: bool, bar_top: f64) -> bool {
    match l.side {
        Side::Left => false,
        Side::Right => true,
        Side::Auto => {
            if l.accum == Accum::Share || ratio != bar_ratio || unit_of(&l.measure) != unit_of(bar) {
                return true;
            }
            let top = line.iter().flatten().fold(0.0f64, |a, &x| a.max(x.abs()));
            !(bar_top <= 0.0 || top <= 0.0 || (top <= bar_top * 5.0 && top * 5.0 >= bar_top))
        }
    }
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

/// 今の期間と、column のほかの絞り込みで絞った行（「＋ 絞る」の値の件数。項目で分けるパネル・スライサーと同じ数え方:
/// 自分の列の絞り込みは外すので、押した値のほかも数が見える）。
pub fn rows_without(t: &Table, b: &Board, column: &str) -> Vec<u32> {
    let h = head(t, b);
    let mut f: Vec<Filter> = b.slicers.iter().filter(|f| f.column != column && t.col(&f.column).is_some()).cloned().collect();
    f.extend(period_filter(b, h.range));
    query::select(t, &f).unwrap_or_default()
}

/// 明細の列を決めていないときに見せる、左からの列の数。
pub const TABLE_COLUMNS: usize = 8;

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
            View::Combo => {
                let x = match p.group.as_deref() {
                    Some(g) => Axis::of(t, g, p.top, p.bucket)?,
                    None => {
                        let tc = time.ok_or("横の列を選んでください（組む欄の「横」。日時の列が無い表では項目の列）")?;
                        let span = range.filter(|_| p.measure.agg.additive()).map(|(a, z)| (a, cx.latest.map_or(z, |l| z.min(l + 1))));
                        Axis::Time { column: tc, bucket: p.bucket, span }
                    }
                };
                let col = p.split.as_deref().map_or(Axis::One, |s| Axis::Cat { column: s, top: SPLIT_TOP });
                let cross = query::crosstab(t, &rows, x, col, &p.measure)?;
                // 線は棒と同じ区切り・同じ並びで数える
                let x = match x {
                    Axis::Time { column, span, .. } => Axis::Time { column, bucket: cross.bucket, span },
                    other => other,
                };
                let bars: Vec<Vec<Option<f64>>> = (0..cross.cols.len()).map(|j| cross.col(j).collect()).collect();
                let bar_top =
                    (0..cross.rows.len()).map(|i| bars.iter().map(|b| b[i].unwrap_or(0.0).max(0.0)).sum::<f64>()).fold(0.0f64, f64::max);
                let lines = p
                    .layers
                    .iter()
                    .map(|l| {
                        let values = accumulate(query::along(t, &rows, x, &cross.rows, &l.measure)?, l)?;
                        let pct = l.accum == Accum::Share || is_ratio(t, &l.measure);
                        let right = right_side(l, &values, pct, &p.measure, ratio, bar_top);
                        let yes_no = |c: &str| t.col(c).is_some_and(|c| c.kind() == Kind::Bool);
                        Ok(ComboLine { name: l.label_with(&yes_no), values, ratio: pct, right })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Out::Combo(Combo {
                    through: through_of(cross.bucket, cross.rows.last(), cx.latest),
                    keys: cross.rows,
                    bucket: cross.bucket,
                    rest: cross.rest_rows,
                    parts: if p.split.is_some() { cross.cols } else { vec![] },
                    bars,
                    bar_ratio: ratio,
                    lines,
                })
            }
            View::Scatter => {
                let x = p.x.as_deref().ok_or("横の列を選んでください（組む欄の「横」）")?;
                let y = p.measure.column.as_deref().ok_or("縦の列を選んでください（組む欄の「縦」）")?;
                Out::Points(query::scatter(t, &rows, x, y, p.split.as_deref().map(|s| (s, SPLIT_TOP)), query::SCATTER_MAX)?)
            }
            View::Hist => {
                let x = p.x.as_deref().ok_or("数の列を選んでください（組む欄の「値の列」）")?;
                Out::Hist(query::histogram(t, &rows, x)?)
            }
            View::Gantt => {
                let start = p.start.as_deref().ok_or("開始の日時の列を選んでください（組む欄の「開始」）")?;
                let end = p.end.as_deref().ok_or("終了の日時の列を選んでください（組む欄の「終了」）")?;
                let spec = crate::gantt::Spec {
                    start,
                    end,
                    lane: p.group.as_deref(),
                    split: p.split.as_deref().map(|s| (s, SPLIT_TOP)),
                    label: p.label.as_deref(),
                    top: p.top,
                    window: range,
                    latest: cx.latest,
                    bucket: p.bucket,
                };
                Out::Gantt(crate::gantt::gantt(t, &rows, &spec)?)
            }
            View::Slicer => {
                let g = p.group.as_deref().ok_or("絞る項目の列を選んでください（組む欄の「項目」）")?;
                Out::Series { series: query::by_category(t, &rows, g, &Measure::count(), SLICER_TOP)?, ratio: false }
            }
            View::Table => {
                let names: Vec<String> = if p.columns.is_empty() {
                    t.columns.iter().take(TABLE_COLUMNS).map(|c| c.name.clone()).collect()
                } else {
                    p.columns.clone()
                };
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
        View::Bar | View::Cross | View::Gantt | View::Combo => p.group.iter().chain(&p.split).map(String::as_str).collect(),
        View::Slicer => p.group.iter().map(String::as_str).collect(),
        View::Column | View::Line | View::Scatter => p.split.iter().map(String::as_str).collect(),
        View::Kpi | View::Table | View::Hist => vec![],
    };
    v.sort_unstable();
    v.dedup();
    v
}

/// 前に数えた答え（同じ表・同じ期間と絞り込みなら、組み方の変わっていないパネルは数え直さない）。
/// 表が替わったら使わない（呼ぶ側が、表と組で持つ）。
#[derive(Clone, Debug, Default)]
pub struct Memo {
    /// 期間・絞り込み・日時の列の指紋
    ctx: Option<u64>,
    /// ボード全体の答えのうち、パネル以外（最新の時刻・期間・行の数・注意）
    head: BoardOut,
    /// パネルの組み方の指紋 → 答え
    panels: std::collections::HashMap<u64, Out>,
    /// 絞った行（今の期間・前の期間・自分の列を外した物）。組み直しても期間と絞り込みが同じなら使い回す
    rows: Picked,
}

/// 絞った行の置き場。
type Picked = std::collections::HashMap<Sel, std::sync::Arc<Vec<u32>>>;

/// どう絞った行か。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Sel {
    /// 今の期間・すべての絞り込み
    Base,
    /// 前の期間・すべての絞り込み
    Prev,
    /// 今の期間・この列の絞り込みを外した物
    Own(Vec<String>),
}

impl Memo {
    /// 覚えている答えの数（試験用）。
    pub fn len(&self) -> usize {
        self.panels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.panels.is_empty()
    }
}

fn fingerprint(v: &impl serde::Serialize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(v).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// パネルの答えに効く物だけの指紋（置き場所・大きさ・ページ・見出し・番号は効かない）。
fn panel_key(p: &Panel) -> u64 {
    let q = Panel { id: 0, title: String::new(), at: None, page: 0, size: p.view.default_size(), ..p.clone() };
    fingerprint(&q)
}

/// 互いに関係ない仕事を、コアの数だけの糸で分けて行う（並びは保つ）。
fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let n = std::thread::available_parallelism().map_or(1, |n| n.get()).min(items.len());
    if n <= 1 {
        return items.iter().map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = std::thread::scope(|sc| {
        let hands: Vec<_> = (0..n)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = vec![];
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(it) = items.get(i) else { break };
                        mine.push((i, f(it)));
                    }
                    mine
                })
            })
            .collect();
        hands.into_iter().flat_map(|h| h.join().expect("数える糸が止まりました")).collect()
    });
    done.sort_unstable_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

/// ボードを数える。
pub fn eval(t: &Table, b: &Board) -> BoardOut {
    eval_with(t, b, &Memo::default()).0
}

/// ボードを数える（前の答えを使い、変わったパネルだけ数え、数えるパネルは同時に数える）。
/// 返す Memo を次に渡す。
pub fn eval_with(t: &Table, b: &Board, memo: &Memo) -> (BoardOut, Memo) {
    let ctx = fingerprint(&(&b.time_column, &b.period, &b.slicers));
    let same = memo.ctx == Some(ctx);
    let mut out = if same { memo.head.clone() } else { head(t, b) };
    let shown: Vec<(&Panel, u64)> = b.on_page(b.page).map(|p| (p, panel_key(p))).collect();
    let missing: Vec<&Panel> = {
        let mut seen = std::collections::HashSet::new();
        shown.iter().filter(|(_, k)| !(same && memo.panels.contains_key(k)) && seen.insert(*k)).map(|(p, _)| *p).collect()
    };
    let mut panels: std::collections::HashMap<u64, Out> = if same {
        // ボードにまだあるパネルの答えは取っておく（ページを戻ったとき・組み直しを戻したとき）
        let live: std::collections::HashSet<u64> = b.panels.iter().map(panel_key).collect();
        memo.panels.iter().filter(|(k, _)| live.contains(k)).map(|(k, o)| (*k, o.clone())).collect()
    } else {
        Default::default()
    };
    let mut rows = if same { memo.rows.clone() } else { Picked::default() };
    if !missing.is_empty() || !same {
        let fresh = count(t, b, &mut out, &missing, &mut rows);
        panels.extend(missing.iter().map(|p| panel_key(p)).zip(fresh));
    }
    let head = BoardOut { panels: vec![], ..out.clone() };
    out.panels =
        shown.iter().map(|(p, k)| (p.id, panels.get(k).cloned().unwrap_or_else(|| Out::Problem("数えられませんでした".into())))).collect();
    (out, Memo { ctx: Some(ctx), head, panels, rows })
}

/// ボード全体の答えのうち、パネル以外（行の数は `count` で入れる）。
fn head(t: &Table, b: &Board) -> BoardOut {
    let mut out = BoardOut { total: t.rows, ..Default::default() };
    // 日時の列が無くなっていたら（ファイルの列が変わった）、期間を使わずに知らせる
    let time_ok = b.time_column.as_deref().is_none_or(|c| t.col(c).is_some_and(|c| c.kind() == Kind::Time));
    if !time_ok {
        out.problems
            .push(format!("日時の列「{}」が表にありません。ボードの設定で選び直してください", b.time_column.clone().unwrap_or_default()));
    }
    out.latest = if time_ok { b.time_column.as_deref().and_then(|c| query::time_span(t, None, c)).map(|(_, z)| z) } else { None };
    out.range = if time_ok { b.period.range(out.latest) } else { None };
    for f in &b.slicers {
        if t.col(&f.column).is_none() {
            out.problems.push(format!("絞り込み「{}」の列が表にないので、使っていません", f.label()));
        }
    }
    out
}

/// 絞った行を作り（rows に無い物だけ）、渡したパネルを同時に数える（答えは渡した順）。out の行の数も入れる。
fn count(t: &Table, b: &Board, out: &mut BoardOut, panels: &[&Panel], rows: &mut Picked) -> Vec<Out> {
    // スライサーのうち、列が無い物は外す（知らせは head で）
    let slicers: Vec<Filter> = b.slicers.iter().filter(|f| t.col(&f.column).is_some()).cloned().collect();
    let with_period = |f: &[&Filter], range: Option<(i64, i64)>| -> Vec<u32> {
        let mut f: Vec<Filter> = f.iter().map(|f| (*f).clone()).collect();
        f.extend(period_filter(b, range));
        query::select(t, &f).unwrap_or_default()
    };
    // 項目で分けるパネルは、自分の項目の列の絞り込みを外して数える（押した項目のほかも見え、続けて押せる。押した物は画面が琥珀で示す）
    let mut owns: Vec<Vec<&str>> =
        panels.iter().map(|p| own_columns(p)).filter(|c| slicers.iter().any(|f| c.contains(&f.column.as_str()))).collect();
    owns.sort();
    owns.dedup();
    // 前の期間（日時の列が無い・使えないときは、最新の時刻が無いので無い）
    let prev = b.period.previous(out.latest);
    let own_key = |c: &[&str]| Sel::Own(c.iter().map(|s| s.to_string()).collect());
    // 絞る仕事のうち、まだ無い物だけを同時に
    let mut want = vec![Sel::Base];
    want.extend(prev.map(|_| Sel::Prev));
    want.extend(owns.iter().map(|c| own_key(c)));
    want.retain(|k| !rows.contains_key(k));
    let all: Vec<&Filter> = slicers.iter().collect();
    let fresh = par_map(&want, |k| match k {
        Sel::Base => with_period(&all, out.range),
        Sel::Prev => with_period(&all, prev),
        Sel::Own(cols) => with_period(&slicers.iter().filter(|f| !cols.contains(&f.column)).collect::<Vec<_>>(), out.range),
    });
    rows.extend(want.into_iter().zip(fresh.into_iter().map(std::sync::Arc::new)));
    let base = rows[&Sel::Base].as_slice();
    out.rows = base.len();
    let cx = Ctx { prev: prev.and(rows.get(&Sel::Prev)).map(|r| r.as_slice()), range: out.range, latest: out.latest };
    let mine: Vec<Option<&[u32]>> = panels.iter().map(|p| rows.get(&own_key(&own_columns(p))).map(|r| r.as_slice())).collect();
    let items: Vec<(&Panel, &[u32])> = panels.iter().zip(mine).map(|(p, r)| (*p, r.unwrap_or(base))).collect();
    par_map(&items, |(p, r)| panel_out(t, b, p, r, &cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Period, SourceRef};
    use crate::layout::Rect;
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

    /// 「＋ 絞る」の件数の行: 期間とほかの列の絞り込みは入れ、その列の絞り込みは外す（ボードの行の数と揃う）。
    #[test]
    fn rows_for_a_column_keep_the_period_and_other_filters_but_not_its_own() {
        let t = crate::sample::table(2000, parse("2026-10-02 12:00").unwrap());
        let mut b = board(&t);
        let in_period = eval(&t, &b).rows;
        assert_eq!(rows_without(&t, &b, "設備").len(), in_period, "期間の行");
        b.slicers.push(Filter::is_in("設備", vec!["CR1".into()]));
        b.slicers.push(Filter::is_in("直", vec!["1直".into()]));
        let on = eval(&t, &b).rows;
        let mine = rows_without(&t, &b, "設備");
        assert!(mine.len() > on, "自分の列の絞り込みは外す");
        b.slicers.retain(|f| f.column != "設備");
        assert_eq!(mine.len(), eval(&t, &b).rows, "ほかの列の絞り込みと期間は入れる");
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
    fn a_memo_counts_only_the_panels_that_changed() {
        let t = crate::sample::table(3000, parse("2026-10-02 12:00").unwrap());
        let mut b = board(&t);
        b.settle();
        let (first, memo) = eval_with(&t, &b, &Memo::default());
        assert_eq!(first, eval(&t, &b), "覚えが空なら、いつもと同じ答え");
        let n = memo.len();
        // 動かしただけ・見出しを変えただけでは、答えは同じ（覚えから出す）
        let id = b.panels[0].id;
        b.place(id, Rect { x: 0, y: 40, w: 8, h: 8 });
        b.panels[0].title = "見出し".into();
        let (moved, memo) = eval_with(&t, &b, &memo);
        assert_eq!(moved, eval(&t, &b));
        assert_eq!(memo.len(), n);
        // 1 つ組み直すと、その答えだけ変わり、ほかは同じ
        let bar = b.panels.iter().position(|p| p.view == View::Bar).unwrap();
        b.panels[bar].top = 3;
        let (changed, memo) = eval_with(&t, &b, &memo);
        assert_eq!(changed, eval(&t, &b));
        // 絞ると全部を数え直す（覚えは使わない）
        b.toggle_value("設備", "SL2");
        let (sliced, memo) = eval_with(&t, &b, &memo);
        assert_eq!(sliced, eval(&t, &b));
        assert!(sliced.rows < changed.rows);
        // 絞ったまま組み直すと、絞った行（自分の列を外した物も）を使い回して、同じ答え
        for p in b.panels.iter_mut().filter(|p| p.view == View::Bar) {
            p.top = 4;
        }
        let (again, _) = eval_with(&t, &b, &memo);
        assert_eq!(again, eval(&t, &b));
    }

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

    /// 複合グラフ: 棒（色分けで積み上げ）と線は同じ横の並び。単位の違う線は右の目盛り、累積比率は 0〜100%。
    #[test]
    fn a_combo_lines_up_bars_and_lines_on_one_axis() {
        use crate::board::{Accum, Layer, Side};
        let t = crate::sample::table(3000, parse("2026-12-18 12:00").unwrap());
        let mut b = board(&t);
        // 推移: 件数を合金で積み上げ、良品の割合（右）と件数の線（左）を重ねる
        let mut c = Panel::new(b.next_panel_id(), View::Combo, Measure::count());
        c.split = Some("合金".into());
        c.layers = vec![Layer::new(Measure::of(Agg::Mean, "良品")), Layer::new(Measure::count())];
        b.panels.push(c.clone());
        // パレート図: 不良区分ごとの件数の棒と、件数の累積比率の線
        let mut pareto = Panel::new(b.next_panel_id(), View::Combo, Measure::count());
        pareto.group = Some("不良区分".into());
        pareto.layers = vec![Layer { accum: Accum::Share, ..Layer::new(Measure::count()) }];
        b.panels.push(pareto.clone());
        // 平均は累計にできない（直し方を言う）
        let mut bad = Panel::new(b.next_panel_id(), View::Combo, Measure::count());
        bad.layers = vec![Layer { accum: Accum::Running, side: Side::Left, ..Layer::new(Measure::of(Agg::Mean, "重量kg")) }];
        b.panels.push(bad.clone());
        let o = eval(&t, &b);
        let out = |id: u64| &o.panels.iter().find(|(i, _)| *i == id).unwrap().1;
        let Out::Combo(x) = out(c.id) else { panic!("{:?}", out(c.id)) };
        assert!(x.bucket.is_some() && x.parts.len() >= 2, "日時で区切り、合金で積み上げる");
        assert!(x.bars.iter().all(|v| v.len() == x.keys.len()) && x.lines.iter().all(|l| l.values.len() == x.keys.len()));
        assert!(x.lines[0].ratio && x.lines[0].right, "割合は右の目盛り");
        assert!(!x.lines[1].right, "棒と同じ件数は左");
        // 件数の線は、積み上げた棒の高さと同じ
        for i in 0..x.keys.len() {
            let stack: f64 = x.bars.iter().map(|v| v[i].unwrap_or(0.0)).sum();
            assert_eq!(Some(stack), x.lines[1].values[i]);
        }
        let Out::Combo(p) = out(pareto.id) else { panic!("{:?}", out(pareto.id)) };
        assert_eq!(p.bucket, None);
        let bars: Vec<f64> = p.bars[0].iter().map(|v| v.unwrap()).collect();
        assert!(bars.windows(2).all(|w| w[0] >= w[1]), "多い順");
        let share: Vec<f64> = p.lines[0].values.iter().map(|v| v.unwrap()).collect();
        assert!(share.windows(2).all(|w| w[0] <= w[1]) && (share.last().unwrap() - 1.0).abs() < 1e-9, "累積比率は 100% で終わる");
        assert!(p.lines[0].right && p.lines[0].ratio);
        let Out::Problem(why) = out(bad.id) else { panic!() };
        assert!(why.contains("累計は件数・合計の線で使えます"), "{why}");
    }
}
