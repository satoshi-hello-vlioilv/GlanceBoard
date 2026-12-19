//! 絞る・数える・まとめる（表の行の番号の一覧〈選んだ行〉の上で）。
//!
//! 文字の列でまとめるときは辞書の番号で数える（字を比べない）ので、行が多くても速い。

use crate::table::{Column, Data, Kind, NULL, Table};
use crate::time::Bucket;
use foldhash::{HashMap, HashMapExt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// 値が無い行を表す字（絞り込みの札・グラフの項目）。
pub const BLANK: &str = "(空白)";

/// 絞る条件。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Cond {
    /// どれかと同じ（文字・整数・はい/いいえ。値なしは BLANK）
    In { values: Vec<String> },
    /// どれとも違う
    NotIn { values: Vec<String> },
    /// 数の範囲（両端を含む）
    Between { min: Option<f64>, max: Option<f64> },
    /// 日時の範囲（from を含み to を含まない ms）
    TimeRange { from: Option<i64>, to: Option<i64> },
}

/// 列 1 つの絞り込み。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub column: String,
    #[serde(flatten)]
    pub cond: Cond,
}

impl Filter {
    pub fn is_in(column: &str, values: Vec<String>) -> Self {
        Filter { column: column.into(), cond: Cond::In { values } }
    }

    /// 打った字から範囲の絞り込みを作る（「＋ 絞る」の下限・上限。片方だけでもよい）。
    /// 日時の上限は、日付だけならその日の終わりまで含める（「10/5 まで」と書いた人は 10/5 も入ると思う）。
    pub fn range(column: &str, kind: Kind, lo: &str, hi: &str) -> Result<Self, String> {
        let (lo, hi) = (lo.trim(), hi.trim());
        if lo.is_empty() && hi.is_empty() {
            return Err("下限か上限のどちらかを入れてください".into());
        }
        let cond = if kind == Kind::Time {
            let at = |t: &str, end: bool| -> Result<Option<i64>, String> {
                if t.is_empty() {
                    return Ok(None);
                }
                let v = crate::time::parse(t).ok_or_else(|| format!("「{t}」を日時として読めません（例: 2026-10-05）"))?;
                Ok(Some(if !end {
                    v
                } else if t.contains(':') {
                    v + 1
                } else {
                    v + crate::time::DAY
                }))
            };
            Cond::TimeRange { from: at(lo, false)?, to: at(hi, true)? }
        } else {
            let num = |t: &str| -> Result<Option<f64>, String> {
                if t.is_empty() {
                    return Ok(None);
                }
                t.replace([',', '，', ' '], "").parse::<f64>().map(Some).map_err(|_| format!("「{t}」を数として読めません"))
            };
            Cond::Between { min: num(lo)?, max: num(hi)? }
        };
        Ok(Filter { column: column.into(), cond })
    }

    /// 札に書く字（「設備: CR1, SL2」「重量: 100〜」）。
    pub fn label(&self) -> String {
        let list = |v: &[String]| {
            if v.len() <= 3 { v.join(", ") } else { format!("{}, {} ほか {} 件", v[0], v[1], v.len() - 2) }
        };
        let num = |x: &Option<f64>| x.map(crate::fmt::number).unwrap_or_default();
        let tm = |x: &Option<i64>| x.map(crate::time::format).unwrap_or_default();
        match &self.cond {
            Cond::In { values } => format!("{}: {}", self.column, list(values)),
            Cond::NotIn { values } => format!("{}: {} 以外", self.column, list(values)),
            Cond::Between { min, max } => format!("{}: {}〜{}", self.column, num(min), num(max)),
            Cond::TimeRange { from, to } => format!("{}: {}〜{}", self.column, tm(from), tm(to)),
        }
    }
}

/// 項目の字（グラフの項目・絞り込みの値。値なしは BLANK）。
pub fn key_text(c: &Column, r: usize) -> String {
    if c.is_null(r) {
        return BLANK.into();
    }
    match &c.data {
        Data::Text { .. } => c.text(r).map(|s| s.to_string()).unwrap_or_default(),
        Data::Int(v) => v[r].map(|x| x.to_string()).unwrap_or_default(),
        Data::Float(v) => v[r].map(crate::fmt::number).unwrap_or_default(),
        Data::Time(v) => v[r].map(crate::time::format).unwrap_or_default(),
        Data::Bool(v) => if v[r] == Some(true) { "はい" } else { "いいえ" }.into(),
    }
}

/// 1 つの条件に合う行か、を答える物（列と条件から 1 度だけ作る）。
fn matcher<'a>(c: &'a Column, cond: &'a Cond) -> Box<dyn Fn(usize) -> bool + 'a> {
    match cond {
        Cond::In { values } | Cond::NotIn { values } => {
            let neg = matches!(cond, Cond::NotIn { .. });
            if let Data::Text { dict, codes } = &c.data {
                let want: HashSet<u32> = values
                    .iter()
                    .filter_map(|v| if v == BLANK { Some(NULL) } else { dict.iter().position(|d| **d == **v).map(|i| i as u32) })
                    .collect();
                Box::new(move |r| want.contains(&codes[r]) != neg)
            } else {
                let want: HashSet<&str> = values.iter().map(String::as_str).collect();
                Box::new(move |r| want.contains(key_text(c, r).as_str()) != neg)
            }
        }
        Cond::Between { min, max } => {
            let (lo, hi) = (min.unwrap_or(f64::NEG_INFINITY), max.unwrap_or(f64::INFINITY));
            Box::new(move |r| c.num(r).is_some_and(|x| x >= lo && x <= hi))
        }
        Cond::TimeRange { from, to } => {
            let (lo, hi) = (from.unwrap_or(i64::MIN), to.unwrap_or(i64::MAX));
            Box::new(move |r| c.time(r).is_some_and(|x| x >= lo && x < hi))
        }
    }
}

/// 条件にすべて合う行の番号。知らない列があれば Err（どの列かを字で）。
pub fn select(t: &Table, filters: &[Filter]) -> Result<Vec<u32>, String> {
    let ms: Vec<Box<dyn Fn(usize) -> bool + '_>> =
        filters.iter().map(|f| t.need(&f.column).map(|c| matcher(c, &f.cond))).collect::<Result<_, _>>()?;
    Ok((0..t.rows).filter(|&r| ms.iter().all(|m| m(r))).map(|r| r as u32).collect())
}

/// 選んだ行を、さらに絞る。
pub fn narrow(t: &Table, rows: &[u32], filters: &[Filter]) -> Result<Vec<u32>, String> {
    if filters.is_empty() {
        return Ok(rows.to_vec());
    }
    let ms: Vec<Box<dyn Fn(usize) -> bool + '_>> =
        filters.iter().map(|f| t.need(&f.column).map(|c| matcher(c, &f.cond))).collect::<Result<_, _>>()?;
    Ok(rows.iter().copied().filter(|&r| ms.iter().all(|m| m(r as usize))).collect())
}

/// 数え方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agg {
    /// 件数（列を決めれば、その列に値がある行の数）
    Count,
    /// 種類の数
    Distinct,
    Sum,
    Mean,
    Min,
    Max,
}

impl Agg {
    pub const ALL: [Agg; 6] = [Agg::Count, Agg::Sum, Agg::Mean, Agg::Max, Agg::Min, Agg::Distinct];

    pub fn label(self) -> &'static str {
        match self {
            Agg::Count => "件数",
            Agg::Distinct => "種類の数",
            Agg::Sum => "合計",
            Agg::Mean => "平均",
            Agg::Min => "最小",
            Agg::Max => "最大",
        }
    }

    /// 足し合わせられる数え方か（「その他」にまとめる・前の期間と比べる割合に意味がある）。
    pub fn additive(self) -> bool {
        matches!(self, Agg::Count | Agg::Sum)
    }

    /// 列が要るか。
    pub fn needs_column(self) -> bool {
        !matches!(self, Agg::Count)
    }

    /// 列の種類に使えるか。
    pub fn fits(self, k: Kind) -> bool {
        match self {
            Agg::Count | Agg::Distinct => true,
            Agg::Sum | Agg::Mean => k.is_numeric() || k == Kind::Bool,
            Agg::Min | Agg::Max => k.is_numeric() || k == Kind::Time,
        }
    }
}

/// 何を数えるか（数え方と列）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    pub agg: Agg,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
}

impl Measure {
    pub fn count() -> Self {
        Measure { agg: Agg::Count, column: None }
    }

    pub fn of(agg: Agg, column: &str) -> Self {
        Measure { agg, column: Some(column.into()) }
    }

    /// 人の言葉（「件数」「重量kg の合計」）。
    pub fn label(&self) -> String {
        match (&self.column, self.agg) {
            (None, a) => a.label().into(),
            (Some(c), Agg::Count) => format!("{c} の件数"),
            (Some(c), a) => format!("{c} の{}", a.label()),
        }
    }

    /// 人の言葉。yes_no: その列がはい/いいえか（はい/いいえの平均は「はい」の割合なので「良品の割合」と呼ぶ）。
    pub fn label_with(&self, yes_no: &dyn Fn(&str) -> bool) -> String {
        match (&self.column, self.agg) {
            (Some(c), Agg::Mean) if yes_no(c) => format!("{c}の割合"),
            _ => self.label(),
        }
    }
}

/// 数える途中の値。
#[derive(Clone, Default)]
struct Acc {
    n: u64,
    sum: f64,
    min: f64,
    max: f64,
    seen: Option<HashSet<u64>>,
}

impl Acc {
    fn new(distinct: bool) -> Self {
        Acc { n: 0, sum: 0.0, min: f64::INFINITY, max: f64::NEG_INFINITY, seen: distinct.then(HashSet::new) }
    }

    fn add(&mut self, x: f64) {
        self.n += 1;
        self.sum += x;
        self.min = self.min.min(x);
        self.max = self.max.max(x);
    }

    fn value(&self, agg: Agg) -> Option<f64> {
        match agg {
            Agg::Count => Some(self.n as f64),
            Agg::Distinct => Some(self.seen.as_ref().map_or(0, HashSet::len) as f64),
            Agg::Sum => Some(self.sum),
            Agg::Mean => (self.n > 0).then(|| self.sum / self.n as f64),
            Agg::Min => (self.n > 0).then_some(self.min),
            Agg::Max => (self.n > 0).then_some(self.max),
        }
    }
}

/// 1 行を数える物（数え方と列から 1 度だけ作る）。
struct Feed<'a> {
    agg: Agg,
    col: Option<&'a Column>,
}

impl<'a> Feed<'a> {
    fn new(t: &'a Table, m: &Measure) -> Result<Self, String> {
        let col = match &m.column {
            Some(c) => Some(t.need(c)?),
            None if m.agg.needs_column() => return Err(format!("{}には列が要ります", m.agg.label())),
            None => None,
        };
        if let Some(c) = col
            && !m.agg.fits(c.kind())
        {
            return Err(format!("列「{}」（{}）は{}で数えられません", c.name, c.kind().label(), m.agg.label()));
        }
        Ok(Feed { agg: m.agg, col })
    }

    fn feed(&self, acc: &mut Acc, r: usize) {
        let Some(c) = self.col else {
            acc.n += 1;
            return;
        };
        if c.is_null(r) {
            return;
        }
        if self.agg == Agg::Distinct {
            let h = match &c.data {
                Data::Text { codes, .. } => codes[r] as u64,
                _ => c.num(r).map(f64::to_bits).unwrap_or(0),
            };
            if let Some(s) = acc.seen.as_mut() {
                s.insert(h);
            }
            acc.n += 1;
        } else if let Some(x) = c.num(r) {
            acc.add(x);
        } else {
            acc.n += 1;
        }
    }

    fn acc(&self) -> Acc {
        Acc::new(self.agg == Agg::Distinct)
    }
}

/// 選んだ行を 1 つの数にする。
pub fn measure(t: &Table, rows: &[u32], m: &Measure) -> Result<Option<f64>, String> {
    let f = Feed::new(t, m)?;
    let mut a = f.acc();
    rows.iter().for_each(|&r| f.feed(&mut a, r as usize));
    Ok(a.value(m.agg))
}

/// 項目（グラフの 1 本）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// 文字などの項目（値なしは BLANK）
    Text(Arc<str>),
    /// 時の区切りの始まり（ms）
    Time(i64),
    /// 上位に入らなかった n 件をまとめた物（クロス集計の最後の行・列）
    Rest(usize),
}

impl Key {
    pub fn text(&self, bucket: Option<Bucket>) -> String {
        match self {
            Key::Text(s) => s.to_string(),
            Key::Time(t) => bucket.map(|b| b.label_of(*t)).unwrap_or_else(|| crate::time::format(*t)),
            Key::Rest(n) => format!("ほか {n} 件"),
        }
    }

    /// 押して絞れる項目か（まとめた「ほか」と時の区切りは絞れない）。
    pub fn is_value(&self) -> bool {
        matches!(self, Key::Text(_))
    }
}

/// まとめた答え（項目と値。並びは項目の順〈時〉か値の大きい順〈項目〉）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    pub keys: Vec<Key>,
    pub values: Vec<Option<f64>>,
    /// 上位に入らなかった項目の数と、足し合わせた値（足せる数え方のときだけ）
    pub rest: Option<(usize, Option<f64>)>,
    pub bucket: Option<Bucket>,
    /// 最後の区切りが途中まで（データの最新の時刻がその区切りの途中）なら、その時刻。
    /// 画面は最後の区切りを淡く描き、「〜まで」と添える（途中の小さな値を「落ちた」と読ませない）。
    pub through: Option<i64>,
}

/// 項目でまとめる（値の大きい順に top 件。残りは rest）。
pub fn by_category(t: &Table, rows: &[u32], column: &str, m: &Measure, top: usize) -> Result<Series, String> {
    let c = t.need(column)?;
    let f = Feed::new(t, m)?;
    let mut groups: Vec<(Key, Acc)> = match &c.data {
        Data::Text { dict, codes } => {
            let mut accs: Vec<Option<Acc>> = vec![None; dict.len() + 1];
            for &r in rows {
                let code = codes[r as usize];
                let i = if code == NULL { dict.len() } else { code as usize };
                f.feed(accs[i].get_or_insert_with(|| f.acc()), r as usize);
            }
            accs.into_iter()
                .enumerate()
                .filter_map(|(i, a)| a.map(|a| (Key::Text(dict.get(i).cloned().unwrap_or_else(|| Arc::from(BLANK))), a)))
                .collect()
        }
        _ => {
            let mut map: HashMap<String, Acc> = HashMap::new();
            for &r in rows {
                f.feed(map.entry(key_text(c, r as usize)).or_insert_with(|| f.acc()), r as usize);
            }
            map.into_iter().map(|(k, a)| (Key::Text(Arc::from(k)), a)).collect()
        }
    };
    // 値の大きい順（同じなら名前の順で、毎回同じ並び）
    groups.sort_by(|(ka, a), (kb, b)| {
        let (x, y) = (a.value(m.agg).unwrap_or(f64::NEG_INFINITY), b.value(m.agg).unwrap_or(f64::NEG_INFINITY));
        y.total_cmp(&x).then_with(|| ka.text(None).cmp(&kb.text(None)))
    });
    let mut s = Series::default();
    let top = top.max(1);
    if groups.len() > top {
        let rest: Vec<_> = groups.split_off(top);
        let total = m.agg.additive().then(|| rest.iter().filter_map(|(_, a)| a.value(m.agg)).sum());
        s.rest = Some((rest.len(), total));
    }
    for (k, a) in groups {
        s.keys.push(k);
        s.values.push(a.value(m.agg));
    }
    Ok(s)
}

/// 時の流れでまとめる（区切りの順。足せる数え方は、間の空いた区切りを 0 で埋める）。
pub fn by_time(t: &Table, rows: &[u32], column: &str, m: &Measure, bucket: Option<Bucket>) -> Result<Series, String> {
    let c = t.need(column)?;
    if c.kind() != Kind::Time {
        return Err(format!("列「{column}」は日時の列ではありません"));
    }
    let f = Feed::new(t, m)?;
    let (mut lo, mut hi) = (i64::MAX, i64::MIN);
    for &r in rows {
        if let Some(x) = c.time(r as usize) {
            lo = lo.min(x);
            hi = hi.max(x);
        }
    }
    let b = bucket.unwrap_or_else(|| Bucket::auto(if lo <= hi { hi - lo } else { 0 }));
    let mut map: BTreeMap<i64, Acc> = BTreeMap::new();
    for &r in rows {
        if let Some(x) = c.time(r as usize) {
            f.feed(map.entry(b.floor(x)).or_insert_with(|| f.acc()), r as usize);
        }
    }
    let mut s = Series { bucket: Some(b), ..Default::default() };
    if map.is_empty() {
        return Ok(s);
    }
    let fill = m.agg.additive();
    let (first, last) = (*map.keys().next().unwrap(), *map.keys().next_back().unwrap());
    let mut k = first;
    let mut guard = 0;
    while k <= last && guard < 5000 {
        match map.get(&k) {
            Some(a) => {
                s.keys.push(Key::Time(k));
                s.values.push(a.value(m.agg));
            }
            None if fill => {
                s.keys.push(Key::Time(k));
                s.values.push(Some(0.0));
            }
            None => {}
        }
        k = b.next(k);
        guard += 1;
    }
    Ok(s)
}

/// 散布図に描く点の数の上限（これより多い行は、表の並びのまま等しい間隔で間引く。形は変わらず、描く速さが一定）。
pub const SCATTER_MAX: usize = 4000;

/// 散布図（行ごとの点）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scatter {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    /// 点の色（keys の番号）。色分けが無ければ空
    pub color: Vec<u8>,
    /// 色分けの項目（多い順。上位に入らなかった物は最後の Key::Rest）
    pub keys: Vec<Key>,
    /// 両方の値がある行の数（描く点は、これを間引いた物）
    pub points: usize,
    /// 両方の値がある全部の行で引いた直線（2 点以上で、どちらも一定でないとき）
    pub fit: Option<Fit>,
    pub x_span: (f64, f64),
    pub y_span: (f64, f64),
    /// 横が日時の列（ms）
    pub x_time: bool,
}

/// 最小二乗の直線 y = slope·x + intercept と、相関の強さ r（-1〜1）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub slope: f64,
    pub intercept: f64,
    pub r: f64,
}

/// 分布（ヒストグラム）の答え: きりのよい幅の区切りごとの行の数と、平均・ばらつき。
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Hist {
    /// 区切りの頭（edges[k]〜edges[k+1] が k 番目。最後の区切りは終わりも含む）
    pub edges: Vec<f64>,
    pub counts: Vec<u64>,
    /// 値のある行の数・値の空いた行の数
    pub n: usize,
    pub blank: usize,
    pub mean: f64,
    /// 標準偏差（ばらつき。n−1 で割る）
    pub sd: f64,
    pub min: f64,
    pub max: f64,
    /// 区切りの字の小数の桁
    pub digits: usize,
}

/// 区切りの数の目安（値の数から。少ないと形が見えず、多いと山がぎざぎざになる）。
pub const HIST_BINS: (usize, usize) = (6, 30);

/// 数の列の分布。区切りの幅は 1・2・2.5・5 × 10 のべき（読める字の区切り）。
pub fn histogram(t: &Table, rows: &[u32], column: &str) -> Result<Hist, String> {
    let c = t.need(column)?;
    if !c.kind().is_numeric() {
        return Err(format!("列「{column}」は数の列ではありません（分布は数の列で描きます）"));
    }
    let vals: Vec<f64> = rows.iter().filter_map(|&r| c.num(r as usize)).filter(|v| v.is_finite()).collect();
    let n = vals.len();
    let blank = rows.len() - n;
    if n == 0 {
        return Ok(Hist { blank, ..Default::default() });
    }
    let (min, max) = vals.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), v| (a.min(*v), z.max(*v)));
    let mean = vals.iter().sum::<f64>() / n as f64;
    let sd = if n > 1 { (vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt() } else { 0.0 };
    // 区切りの数: スタージェスの目安（log2 n + 1）を範囲に収める
    let want = ((n as f64).log2().ceil() as usize + 1).clamp(HIST_BINS.0, HIST_BINS.1);
    let span = max - min;
    let step = if span > 0.0 {
        let raw = span / want as f64;
        let p = 10f64.powf(raw.log10().floor());
        [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * p).find(|s| *s >= raw).unwrap_or(10.0 * p)
    } else {
        1.0
    };
    let lo = (min / step).floor() * step;
    // 最後の区切りは終わりも含む（いちばん大きい値が区切りの境なら、1 つだけの区切りを足さない）
    let k = (((max - lo) / step).ceil() as usize).max(1);
    let mut counts = vec![0u64; k];
    for v in &vals {
        counts[(((v - lo) / step).floor() as usize).min(k - 1)] += 1;
    }
    let edges: Vec<f64> = (0..=k).map(|i| lo + i as f64 * step).collect();
    let digits = (-step.log10().floor()).max(0.0) as usize + usize::from(step / 10f64.powf(step.log10().floor()) == 2.5);
    Ok(Hist { edges, counts, n, blank, mean, sd, min, max, digits })
}

/// 行ごとの点を集める。横は数か日時の列、縦は数の列。split（列と色の数）で色を分ける。
pub fn scatter(t: &Table, rows: &[u32], x: &str, y: &str, split: Option<(&str, usize)>, limit: usize) -> Result<Scatter, String> {
    let (cx, cy) = (t.need(x)?, t.need(y)?);
    if !(cx.kind().is_numeric() || cx.kind() == Kind::Time) {
        return Err(format!("列「{x}」は数の列ではありません（散布図の横は数か日時の列）"));
    }
    if !cy.kind().is_numeric() {
        return Err(format!("列「{y}」は数の列ではありません（散布図の縦は数の列）"));
    }
    let both: Vec<u32> = rows.iter().copied().filter(|&r| cx.num(r as usize).is_some() && cy.num(r as usize).is_some()).collect();
    let n = both.len();
    let at = |r: u32| (cx.num(r as usize).unwrap_or(0.0), cy.num(r as usize).unwrap_or(0.0));
    // 直線と範囲は間引く前の全部の行で（間引きで答えが揺れない）
    let (mut sx, mut sy) = (0.0, 0.0);
    let (mut xs, mut ys) = ((f64::INFINITY, f64::NEG_INFINITY), (f64::INFINITY, f64::NEG_INFINITY));
    for &r in &both {
        let (a, b) = at(r);
        (sx, sy) = (sx + a, sy + b);
        xs = (xs.0.min(a), xs.1.max(a));
        ys = (ys.0.min(b), ys.1.max(b));
    }
    let fit = (n >= 2)
        .then(|| {
            let (mx, my) = (sx / n as f64, sy / n as f64);
            let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
            for &r in &both {
                let (a, b) = at(r);
                let (dx, dy) = (a - mx, b - my);
                (sxx, syy, sxy) = (sxx + dx * dx, syy + dy * dy, sxy + dx * dy);
            }
            (sxx > 0.0 && syy > 0.0).then(|| {
                let slope = sxy / sxx;
                Fit { slope, intercept: my - slope * mx, r: sxy / (sxx * syy).sqrt() }
            })
        })
        .flatten();
    // 色分け: 多い順に top 色、残りは「ほか」
    let (keys, slot) = match split {
        Some((column, top)) => {
            let k = keyed(t, &both, Axis::Cat { column, top })?;
            let mut count = vec![0usize; k.keys.len()];
            for &c in &k.code {
                count[c as usize] += 1;
            }
            let mut order: Vec<usize> = (0..count.len()).filter(|&i| count[i] > 0).collect();
            order.sort_by(|&a, &b| count[b].cmp(&count[a]).then_with(|| k.keys[a].text(None).cmp(&k.keys[b].text(None))));
            let top = top.clamp(1, u8::MAX as usize - 1);
            let rest = order.len().saturating_sub(top);
            let mut slot = vec![top as u8; count.len()];
            let mut keys = vec![];
            for (pos, &i) in order.iter().take(top).enumerate() {
                slot[i] = pos as u8;
                keys.push(k.keys[i].clone());
            }
            if rest > 0 {
                keys.push(Key::Rest(rest));
            }
            (keys, k.code.into_iter().map(|c| slot[c as usize]).collect::<Vec<u8>>())
        }
        None => (vec![], vec![]),
    };
    // 間引く（表の並びのまま等しい間隔で）
    let take = n.min(limit.max(1));
    let mut out = Scatter { keys, points: n, fit, x_time: cx.kind() == Kind::Time, ..Default::default() };
    if n > 0 {
        (out.x_span, out.y_span) = (xs, ys);
    }
    for i in 0..take {
        let j = if take == n { i } else { i * n / take };
        let (a, b) = at(both[j]);
        out.x.push(a);
        out.y.push(b);
        if !slot.is_empty() {
            out.color.push(slot[j]);
        }
    }
    Ok(out)
}

/// 項目の分け方（クロス集計の行・列）。
#[derive(Clone, Copy, Debug)]
pub enum Axis<'a> {
    /// 文字などの値（多い順に top 件。残りは「ほか」）
    Cat { column: &'a str, top: usize },
    /// 時の区切り（時の順にすべて。span があれば、その間の区切りを空いていても並べる）
    Time { column: &'a str, bucket: Option<Bucket>, span: Option<(i64, i64)> },
    /// 分けない（全部を 1 つ。色分けの無い棒を、色分けのある物と同じ形で数える）
    One,
}

impl<'a> Axis<'a> {
    /// 列の種類から分け方を決める（日時の列は時の区切り、ほかは値）。
    pub fn of(t: &Table, column: &'a str, top: usize, bucket: Option<Bucket>) -> Result<Self, String> {
        Ok(if t.need(column)?.kind() == Kind::Time { Axis::Time { column, bucket, span: None } } else { Axis::Cat { column, top } })
    }
}

/// 時の区切りの数の上限（多すぎると描けず、覚えも食う）。
const MAX_BUCKETS: usize = 5000;
/// 行に当てる番号が無い（値が無い時刻など）。
const SKIP: u32 = u32::MAX;

/// 選んだ行ごとの項目の番号と、番号の項目。
struct Keyed {
    code: Vec<u32>,
    keys: Vec<Key>,
    time: bool,
    bucket: Option<Bucket>,
}

fn keyed(t: &Table, rows: &[u32], axis: Axis) -> Result<Keyed, String> {
    match axis {
        Axis::Cat { column, .. } => {
            let c = t.need(column)?;
            Ok(match &c.data {
                Data::Text { dict, codes } => {
                    let blank = dict.len() as u32;
                    let code = rows.iter().map(|&r| codes[r as usize]).map(|k| if k == NULL { blank } else { k }).collect();
                    let mut keys: Vec<Key> = dict.iter().map(|d| Key::Text(d.clone())).collect();
                    keys.push(Key::Text(Arc::from(BLANK)));
                    Keyed { code, keys, time: false, bucket: None }
                }
                _ => {
                    let mut seen: HashMap<String, u32> = HashMap::new();
                    let mut keys = vec![];
                    let code = rows
                        .iter()
                        .map(|&r| {
                            let k = key_text(c, r as usize);
                            *seen.entry(k).or_insert_with_key(|k| {
                                keys.push(Key::Text(Arc::from(k.as_str())));
                                keys.len() as u32 - 1
                            })
                        })
                        .collect();
                    Keyed { code, keys, time: false, bucket: None }
                }
            })
        }
        Axis::One => Ok(Keyed { code: vec![0; rows.len()], keys: vec![Key::Text(Arc::from(""))], time: false, bucket: None }),
        Axis::Time { column, bucket, span } => {
            let c = t.need(column)?;
            if c.kind() != Kind::Time {
                return Err(format!("列「{column}」は日時の列ではありません"));
            }
            let (lo, hi) = match span {
                Some((a, z)) => (a, z - 1),
                None => rows.iter().filter_map(|&r| c.time(r as usize)).fold((i64::MAX, i64::MIN), |(a, z), x| (a.min(x), z.max(x))),
            };
            let b = bucket.unwrap_or_else(|| Bucket::auto(if lo <= hi { hi - lo } else { 0 }));
            let mut keys = vec![];
            if lo <= hi {
                let (mut k, last) = (b.floor(lo), b.floor(hi));
                while k <= last {
                    if keys.len() >= MAX_BUCKETS {
                        return Err(format!("{}だと区切りが多すぎます（区切りを大きくしてください）", b.label()));
                    }
                    keys.push(k);
                    k = b.next(k);
                }
            }
            let at: HashMap<i64, u32> = keys.iter().enumerate().map(|(i, &k)| (k, i as u32)).collect();
            let code = rows.iter().map(|&r| c.time(r as usize).and_then(|x| at.get(&b.floor(x)).copied()).unwrap_or(SKIP)).collect();
            Ok(Keyed { code, keys: keys.into_iter().map(Key::Time).collect(), time: true, bucket: Some(b) })
        }
    }
}

/// 2 つの項目で数えた表（行 × 列）。積み上げの棒・色分けの線・クロス集計の表の元。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cross {
    pub rows: Vec<Key>,
    pub cols: Vec<Key>,
    /// 行ごとに列の数だけ（rows.len() × cols.len()）
    pub cells: Vec<Option<f64>>,
    pub row_total: Vec<Option<f64>>,
    pub col_total: Vec<Option<f64>>,
    pub total: Option<f64>,
    /// 上位に入らなかった行・列の数（足せる数え方なら、最後の Key::Rest にまとめてある）
    pub rest_rows: usize,
    pub rest_cols: usize,
    /// 行が時の区切りなら、その区切り
    pub bucket: Option<Bucket>,
    /// 最後の区切りが途中まで（Series::through と同じ）
    pub through: Option<i64>,
}

impl Cross {
    pub fn cell(&self, r: usize, c: usize) -> Option<f64> {
        self.cells[r * self.cols.len() + c]
    }

    /// 行の値（列の順）。
    pub fn row(&self, r: usize) -> &[Option<f64>] {
        let n = self.cols.len();
        &self.cells[r * n..(r + 1) * n]
    }

    /// 列の値（行の順）。
    pub fn col(&self, c: usize) -> impl Iterator<Item = Option<f64>> + '_ {
        (0..self.rows.len()).map(move |r| self.cell(r, c))
    }
}

/// 項目を上位とその他に分ける（値の項目は多い順に top 件、時は全部を時の順）。
/// 返すのは、残す番号の並びと、各番号の置き先（残すなら並びの位置、まとめるなら並びの長さ、捨てるなら SKIP）と、残さなかった数。
fn rank(k: &Keyed, accs: &[Acc], hit: &[bool], top: usize, agg: Agg) -> (Vec<u32>, Vec<u32>, usize) {
    let mut keep: Vec<u32> = (0..k.keys.len() as u32).filter(|&i| k.time || hit[i as usize]).collect();
    let mut rest = 0;
    if !k.time {
        keep.sort_by(|&a, &b| {
            let v = |i: u32| accs[i as usize].value(agg).unwrap_or(f64::NEG_INFINITY);
            v(b).total_cmp(&v(a)).then_with(|| k.keys[a as usize].text(None).cmp(&k.keys[b as usize].text(None)))
        });
        let top = top.max(1);
        if keep.len() > top {
            rest = keep.len() - top;
        }
    }
    let shown = keep.len() - rest;
    let merged = if rest > 0 && agg.additive() { shown as u32 } else { SKIP };
    let mut slot = vec![SKIP; k.keys.len()];
    for (pos, &i) in keep.iter().enumerate() {
        slot[i as usize] = if pos < shown { pos as u32 } else { merged };
    }
    keep.truncate(shown);
    (keep, slot, rest)
}

/// 2 つの項目でまとめる。行も列も、値の項目は多い順に上位だけ（足せる数え方なら残りを「ほか」にまとめる）、時は時の順。
pub fn crosstab(t: &Table, rows: &[u32], row: Axis, col: Axis, m: &Measure) -> Result<Cross, String> {
    let f = Feed::new(t, m)?;
    let (kr, kc) = (keyed(t, rows, row)?, keyed(t, rows, col)?);
    let (nr, nc) = (kr.keys.len(), kc.keys.len());
    // 1 回目: 行・列ごとの合計（並べる順を決める）
    let (mut ra, mut ca, mut all) = (vec![f.acc(); nr], vec![f.acc(); nc], f.acc());
    let (mut rh, mut ch) = (vec![false; nr], vec![false; nc]);
    for (x, &r) in rows.iter().enumerate() {
        let (i, j) = (kr.code[x], kc.code[x]);
        if i == SKIP || j == SKIP {
            continue;
        }
        let (i, j, r) = (i as usize, j as usize, r as usize);
        f.feed(&mut ra[i], r);
        f.feed(&mut ca[j], r);
        f.feed(&mut all, r);
        rh[i] = true;
        ch[j] = true;
    }
    let top = |a: Axis| if let Axis::Cat { top, .. } = a { top } else { usize::MAX };
    let (rk, rs, rest_rows) = rank(&kr, &ra, &rh, top(row), m.agg);
    let (ck, cs, rest_cols) = rank(&kc, &ca, &ch, top(col), m.agg);
    let merged = m.agg.additive();
    let (w, h) = (ck.len() + usize::from(merged && rest_cols > 0), rk.len() + usize::from(merged && rest_rows > 0));
    // 2 回目: 升ごとに数える（残す行・列だけ。小さな表なので升を並べて持つ）
    let mut cells: Vec<Option<Acc>> = vec![None; w * h];
    for (x, &r) in rows.iter().enumerate() {
        let (i, j) = (kr.code[x], kc.code[x]);
        if i == SKIP || j == SKIP {
            continue;
        }
        let (si, sj) = (rs[i as usize], cs[j as usize]);
        if si == SKIP || sj == SKIP {
            continue;
        }
        f.feed(cells[si as usize * w + sj as usize].get_or_insert_with(|| f.acc()), r as usize);
    }
    let empty = if merged { Some(0.0) } else { None };
    let total_of = |keep: &[u32], accs: &[Acc], slot: &[u32], extra: bool| -> Vec<Option<f64>> {
        let mut v: Vec<Option<f64>> = keep.iter().map(|&i| accs[i as usize].value(m.agg)).collect();
        if extra {
            let n = keep.len() as u32;
            v.push(Some(slot.iter().zip(accs).filter(|(s, _)| **s == n).filter_map(|(_, a)| a.value(m.agg)).sum()));
        }
        v
    };
    let keys = |k: &Keyed, keep: &[u32], extra: usize| -> Vec<Key> {
        let mut v: Vec<Key> = keep.iter().map(|&i| k.keys[i as usize].clone()).collect();
        if extra > 0 && merged {
            v.push(Key::Rest(extra));
        }
        v
    };
    Ok(Cross {
        rows: keys(&kr, &rk, rest_rows),
        cols: keys(&kc, &ck, rest_cols),
        cells: cells.into_iter().map(|a| a.map_or(empty, |a| a.value(m.agg))).collect(),
        row_total: total_of(&rk, &ra, &rs, merged && rest_rows > 0),
        col_total: total_of(&ck, &ca, &cs, merged && rest_cols > 0),
        total: all.value(m.agg),
        rest_rows,
        rest_cols,
        bucket: kr.bucket,
        through: None,
    })
}

/// 決まった並びの項目ごとに数える（複合グラフの線を、棒と同じ横の並びにそろえる）。
/// 並びに無い項目の行は、並びの最後が「ほか」（Key::Rest）ならそこで数え（どの数え方でも、まとめた行で数え直す）、無ければ数えない。
/// 足せる数え方で行が無い項目は 0、ほかは値なし。
pub fn along(t: &Table, rows: &[u32], axis: Axis, keys: &[Key], m: &Measure) -> Result<Vec<Option<f64>>, String> {
    let f = Feed::new(t, m)?;
    let k = keyed(t, rows, axis)?;
    let at: HashMap<&Key, usize> = keys.iter().enumerate().map(|(i, k)| (k, i)).collect();
    let rest = keys.iter().position(|k| matches!(k, Key::Rest(_)));
    let slot: Vec<Option<usize>> = k.keys.iter().map(|key| at.get(key).copied().or(rest)).collect();
    let mut accs: Vec<Option<Acc>> = vec![None; keys.len()];
    for (x, &r) in rows.iter().enumerate() {
        let c = k.code[x];
        if c == SKIP {
            continue;
        }
        if let Some(i) = slot[c as usize] {
            f.feed(accs[i].get_or_insert_with(|| f.acc()), r as usize);
        }
    }
    let empty = if m.agg.additive() { Some(0.0) } else { None };
    Ok(accs.into_iter().map(|a| a.map_or(empty, |a| a.value(m.agg))).collect())
}

/// 選んだ行を並べ替えて、先頭の limit 行の番号を返す（列が無ければ元の順）。
pub fn sorted_rows(t: &Table, rows: &[u32], sort: Option<(&str, bool)>, limit: usize) -> Vec<u32> {
    let mut v = rows.to_vec();
    if let Some((name, desc)) = sort
        && let Some(c) = t.col(name)
    {
        let cmp = |a: &u32, b: &u32| {
            let (a, b) = (*a as usize, *b as usize);

            match (&c.data, c.is_null(a), c.is_null(b)) {
                (_, true, true) => std::cmp::Ordering::Equal,
                (_, true, false) => std::cmp::Ordering::Greater,
                (_, false, true) => std::cmp::Ordering::Less,
                (Data::Text { .. }, _, _) => {
                    let o = c.text(a).cmp(&c.text(b));
                    if desc { o.reverse() } else { o }
                }
                _ => {
                    let o = c.num(a).unwrap_or(0.0).total_cmp(&c.num(b).unwrap_or(0.0));
                    if desc { o.reverse() } else { o }
                }
            }
        };
        if v.len() > limit {
            v.select_nth_unstable_by(limit, cmp);
            v.truncate(limit);
        }
        v.sort_by(cmp);
    }
    v.truncate(limit);
    v
}

/// 日時の列の、選んだ行の中の最も早い・遅い時刻。
pub fn time_span(t: &Table, rows: Option<&[u32]>, column: &str) -> Option<(i64, i64)> {
    let c = t.col(column)?;
    let Data::Time(v) = &c.data else { return None };
    let it: Box<dyn Iterator<Item = Option<i64>>> = match rows {
        Some(rs) => Box::new(rs.iter().map(|&r| v[r as usize])),
        None => Box::new(v.iter().copied()),
    };
    it.flatten().fold(None, |a, x| Some(a.map_or((x, x), |(lo, hi): (i64, i64)| (lo.min(x), hi.max(x)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::TextBuilder;
    use crate::time::parse;

    fn table() -> Table {
        let mut eq = TextBuilder::default();
        for s in [Some("CR1"), Some("SL2"), Some("CR1"), None, Some("CR1"), Some("ANF")] {
            eq.push(s);
        }
        let t = ["2026-10-01 08:00", "2026-10-01 20:00", "2026-10-02 09:00", "2026-10-04 10:00", "2026-10-04 11:00", "2026-10-04 23:00"];
        Table::new(
            "実績",
            vec![
                Column::new("設備", eq.finish()),
                Column::new("重量", Data::Float(vec![Some(10.), Some(5.), Some(20.), Some(1.), None, Some(4.)])),
                Column::new("開始", Data::Time(t.iter().map(|s| parse(s)).collect())),
                Column::new("ロット", Data::Int(vec![Some(1), Some(2), Some(1), Some(3), Some(4), Some(4)])),
            ],
        )
    }

    #[test]
    fn filters_combine_and_blank_is_a_value() {
        let t = table();
        let all = select(&t, &[]).unwrap();
        assert_eq!(all.len(), 6);
        assert_eq!(select(&t, &[Filter::is_in("設備", vec!["CR1".into()])]).unwrap(), vec![0, 2, 4]);
        assert_eq!(select(&t, &[Filter::is_in("設備", vec![BLANK.into()])]).unwrap(), vec![3]);
        let f = Filter { column: "設備".into(), cond: Cond::NotIn { values: vec!["CR1".into()] } };
        assert_eq!(select(&t, &[f]).unwrap(), vec![1, 3, 5]);
        let b = Filter { column: "重量".into(), cond: Cond::Between { min: Some(4.), max: Some(10.) } };
        assert_eq!(select(&t, std::slice::from_ref(&b)).unwrap(), vec![0, 1, 5]);
        let tr = Filter { column: "開始".into(), cond: Cond::TimeRange { from: parse("2026-10-02"), to: parse("2026-10-05") } };
        assert_eq!(narrow(&t, &[0, 2, 4, 5], &[tr]).unwrap(), vec![2, 4, 5]);
        assert_eq!(select(&t, &[Filter::is_in("ロット", vec!["4".into()])]).unwrap(), vec![4, 5], "整数の列も字で選ぶ");
        assert!(select(&t, &[Filter::is_in("無い列", vec![])]).unwrap_err().contains("無い列"));
        assert_eq!(b.label(), "重量: 4〜10");
    }

    #[test]
    fn measures_each_way() {
        let t = table();
        let all = select(&t, &[]).unwrap();
        let v = |m: Measure| measure(&t, &all, &m).unwrap();
        assert_eq!(v(Measure::count()), Some(6.));
        assert_eq!(v(Measure::of(Agg::Count, "重量")), Some(5.), "列を決めた件数は値のある行");
        assert_eq!(v(Measure::of(Agg::Sum, "重量")), Some(40.));
        assert_eq!(v(Measure::of(Agg::Mean, "重量")), Some(8.));
        assert_eq!(v(Measure::of(Agg::Max, "重量")), Some(20.));
        assert_eq!(v(Measure::of(Agg::Distinct, "設備")), Some(3.), "値なしは数えない");
        assert_eq!(v(Measure::of(Agg::Distinct, "ロット")), Some(4.));
        assert_eq!(measure(&t, &[], &Measure::of(Agg::Mean, "重量")).unwrap(), None, "行が無ければ平均は無い");
        assert!(measure(&t, &all, &Measure::of(Agg::Sum, "設備")).is_err(), "文字の列は足せない");
    }

    #[test]
    fn groups_by_category_with_the_rest() {
        let t = table();
        let all = select(&t, &[]).unwrap();
        let s = by_category(&t, &all, "設備", &Measure::count(), 2).unwrap();
        assert_eq!(s.keys, vec![Key::Text("CR1".into()), Key::Text(BLANK.into())]);
        assert_eq!(s.values, vec![Some(3.), Some(1.)]);
        assert_eq!(s.rest, Some((2, Some(2.))));
        let s = by_category(&t, &all, "設備", &Measure::of(Agg::Mean, "重量"), 1).unwrap();
        assert_eq!(s.keys, vec![Key::Text("CR1".into())]);
        assert_eq!(s.values, vec![Some(15.)]);
        assert_eq!(s.rest, Some((3, None)), "平均は足せないので、その他の値は出さない");
    }

    #[test]
    fn groups_by_time_and_fills_gaps() {
        let t = table();
        let all = select(&t, &[]).unwrap();
        let s = by_time(&t, &all, "開始", &Measure::count(), Some(Bucket::Day)).unwrap();
        assert_eq!(s.keys.len(), 4, "10/1〜10/4 の 4 日（10/3 は 0）");
        assert_eq!(s.values, vec![Some(2.), Some(1.), Some(0.), Some(3.)]);
        let s = by_time(&t, &all, "開始", &Measure::of(Agg::Mean, "重量"), Some(Bucket::Day)).unwrap();
        assert_eq!(s.keys.len(), 3, "平均は空いた日を埋めない");
        assert!(by_time(&t, &all, "設備", &Measure::count(), None).is_err());
    }

    #[test]
    fn sorts_rows_and_keeps_blanks_last() {
        let t = table();
        let all = select(&t, &[]).unwrap();
        assert_eq!(sorted_rows(&t, &all, Some(("重量", true)), 3), vec![2, 0, 1]);
        assert_eq!(sorted_rows(&t, &all, Some(("重量", false)), 6).last(), Some(&4), "値なしは最後");
        assert_eq!(time_span(&t, None, "開始"), Some((parse("2026-10-01 08:00").unwrap(), parse("2026-10-04 23:00").unwrap())));
    }

    #[test]
    fn histogram_counts_rows_in_round_steps() {
        let t = table();
        let all = select(&t, &[]).unwrap();
        // 重量(10,5,20,1,-,4): 幅 5 の区切り 0〜20。20 はいちばん上の区切りに入る
        let h = histogram(&t, &all, "重量").unwrap();
        assert_eq!((h.n, h.blank), (5, 1));
        assert_eq!(h.edges, vec![0., 5., 10., 15., 20.]);
        assert_eq!(h.counts, vec![2, 1, 1, 1]);
        assert!((h.mean - 8.0).abs() < 1e-9 && h.sd > 0.0);
        assert!(histogram(&t, &all, "設備").is_err(), "文字の列は分布にできない");
        let one = histogram(&t, &all[..1], "重量").unwrap();
        assert_eq!((one.counts.len(), one.sd), (1, 0.0), "1 つの値でも 1 本の棒");
    }

    #[test]
    fn scatter_fits_a_line_on_every_row_and_thins_the_points() {
        let t = table();
        let all = select(&t, &[]).unwrap();
        // ロット(1,2,1,3,4,4) と 重量(10,5,20,1,-,4): 重量の無い 1 行は点にしない
        let s = scatter(&t, &all, "ロット", "重量", Some(("設備", 1)), 3).unwrap();
        assert_eq!(s.points, 5);
        assert_eq!(s.x.len(), 3, "3 点に間引く");
        assert_eq!((s.x_span, s.y_span), ((1., 4.), (1., 20.)), "範囲は間引く前の全部で");
        let f = s.fit.unwrap();
        assert!(f.r < -0.5 && f.slope < 0.0, "ロットが大きいほど軽い: {f:?}");
        // 色: CR1(2 点) が 1 色目、残り 3 つ（ANF・SL2・空白）は「ほか」
        assert_eq!(s.keys, vec![Key::Text("CR1".into()), Key::Rest(3)]);
        assert!(s.color.iter().all(|&c| c <= 1));
        assert!(scatter(&t, &all, "設備", "重量", None, 10).is_err(), "文字の列は横に使えない");
        let one = scatter(&t, &all[..1], "ロット", "重量", None, 10).unwrap();
        assert_eq!((one.points, one.fit), (1, None), "1 点では直線を引かない");
    }

    #[test]
    fn crosstab_ranks_both_ways_and_merges_the_rest() {
        let t = table();
        let all = select(&t, &[]).unwrap();
        let x =
            crosstab(&t, &all, Axis::Cat { column: "設備", top: 2 }, Axis::Cat { column: "ロット", top: 2 }, &Measure::count()).unwrap();
        // 行: CR1(3)・BLANK(1)…は同数 1 が 3 つ（ANF・SL2・空白）なので名前の順で (空白) → ほか 2 件
        assert_eq!(x.rows, vec![Key::Text("CR1".into()), Key::Text(BLANK.into()), Key::Rest(2)]);
        // 列: ロット 1(2)・4(2) → ほか 2 件（2・3）
        assert_eq!(x.cols, vec![Key::Text("1".into()), Key::Text("4".into()), Key::Rest(2)]);
        assert_eq!(x.row(0), &[Some(2.), Some(1.), Some(0.)], "CR1 はロット 1 が 2・4 が 1");
        assert_eq!(x.row(2), &[Some(0.), Some(1.), Some(1.)], "ANF(4)・SL2(2)");
        assert_eq!(x.row_total, vec![Some(3.), Some(1.), Some(2.)]);
        assert_eq!(x.col_total, vec![Some(2.), Some(2.), Some(2.)]);
        assert_eq!(x.total, Some(6.));
        assert_eq!(x.cells.iter().flatten().sum::<f64>(), 6.0, "升を足すと全部");
        // 平均は足せないので、ほかは捨てて数だけ
        let x = crosstab(
            &t,
            &all,
            Axis::Cat { column: "設備", top: 1 },
            Axis::Cat { column: "ロット", top: 9 },
            &Measure::of(Agg::Mean, "重量"),
        )
        .unwrap();
        assert_eq!((x.rows.len(), x.rest_rows), (1, 3));
        assert_eq!(x.row_total, vec![Some(15.)]);
    }

    #[test]
    fn crosstab_by_time_keeps_every_bucket() {
        let t = table();
        let all = select(&t, &[]).unwrap();
        let row = Axis::Time { column: "開始", bucket: Some(Bucket::Day), span: None };
        let x = crosstab(&t, &all, row, Axis::Cat { column: "設備", top: 9 }, &Measure::count()).unwrap();
        assert_eq!(x.rows.len(), 4, "10/1〜10/4（10/3 は空いていても並べる）");
        assert_eq!(x.row_total, vec![Some(2.), Some(1.), Some(0.), Some(3.)]);
        assert!(x.row(2).iter().all(|v| *v == Some(0.)), "件数は空いた日を 0 で");
        assert_eq!(x.bucket, Some(Bucket::Day));
        let span = Some((parse("2026-09-29").unwrap(), parse("2026-10-06").unwrap()));
        let x = crosstab(
            &t,
            &all,
            Axis::Time { column: "開始", bucket: Some(Bucket::Day), span },
            Axis::Cat { column: "設備", top: 9 },
            &Measure::count(),
        )
        .unwrap();
        assert_eq!(x.rows.len(), 7, "期間の頭から終わりまで");
        assert!(Axis::of(&t, "開始", 5, None).is_ok_and(|a| matches!(a, Axis::Time { .. })));
    }

    #[test]
    fn typed_ranges_become_filters() {
        use crate::time::{DAY, parse};
        let f = Filter::range("重量kg", Kind::Float, "1,000", "").unwrap();
        assert_eq!(f.cond, Cond::Between { min: Some(1000.0), max: None });
        let f = Filter::range("開始日時", Kind::Time, "2026-10-01", "2026-10-05").unwrap();
        assert_eq!(f.cond, Cond::TimeRange { from: parse("2026-10-01"), to: Some(parse("2026-10-05").unwrap() + DAY) });
        assert!(Filter::range("重量kg", Kind::Float, "", " ").is_err());
        assert!(Filter::range("重量kg", Kind::Float, "abc", "").unwrap_err().contains("abc"));
    }
}
