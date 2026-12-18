//! 表を組み合わせる（いくつものファイル・表を 1 つの表にして、同じボードで見る）。
//!
//! - **横につなぐ**（結合）: 左の表の行ごとに、右の表から「つなぐ列」の値が同じ行を探し、その列を足す。
//!   右に合う行が無ければ空。右に同じ値の行が何行あっても、使うのは最初の 1 行（マスタを引く使い方。行は増やさない）。
//! - **縦につなぐ**（追加）: 列の名前が同じ表（月ごとのファイルなど）の行を下へ足す。無い列は空。
//!   どの表から来た行かが分かるよう、「元の表」の列を足す。
//!
//! 組み合わせた答えも普通の `Table` なので、絞る・数える・グラフはそのまま使える。
//! 文字の列は辞書（字の一覧）を写さず、行の番号だけを集め直す（右の表の字は 1 度だけ持つ）。

use crate::board::SourceRef;
use crate::table::{Column, Data, Kind, NULL, Table, TextBuilder};
use foldhash::{HashMap, HashMapExt};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// 縦につないだとき、どの表の行かを書く列の名前。
pub const ORIGIN: &str = "元の表";

/// 組み合わせ 1 つ（ボードに覚える）。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Link {
    /// 横につなぐ: 左の列 `left` と、右の表 `source` の列 `right` の値が同じ行
    Join { source: SourceRef, left: String, right: String },
    /// 縦につなぐ
    Append { source: SourceRef },
}

impl Link {
    pub fn source(&self) -> &SourceRef {
        match self {
            Link::Join { source, .. } | Link::Append { source } => source,
        }
    }

    /// つないだ表の名前。元の表と同じファイルなら表の名前だけ（ファイル名まで書くと長くて読まれない）。
    pub fn name_from(&self, base: &std::path::Path) -> String {
        let s = self.source();
        if s.path == base { s.table.clone() } else { s.label() }
    }

    /// つなぎ方（「設備 で横につないだ」）。
    pub fn how(&self) -> String {
        match self {
            Link::Join { left, right, .. } if left == right => format!("{left} で横につないだ"),
            Link::Join { left, right, .. } => format!("{left} ＝ {right} で横につないだ"),
            Link::Append { .. } => "縦につないだ".into(),
        }
    }

    /// 知らせに書く言葉（「設備マスタ を 設備 で横につないだ」）。
    pub fn label_from(&self, base: &std::path::Path) -> String {
        format!("{} を {}", self.name_from(base), self.how())
    }
}

/// 横につないだ結果の数（知らせに出す）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JoinStats {
    /// 右に合う行があった左の行の数
    pub matched: usize,
    /// 右に合う行が無かった左の行の数（つなぐ列が空の行を含む）
    pub unmatched: usize,
    /// 右の表で、同じ値が 2 行以上あった値の数（最初の行を使った）
    pub duplicates: usize,
}

/// 組み合わせた表の、列のまとまり（左の欄で、どの表の列かを分けて見せる）。
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// まとまりの名前（元の表の名前）
    pub label: String,
    /// どの組み合わせで足した列か（元の表なら None）
    pub link: Option<usize>,
    pub columns: Vec<String>,
}

/// 組み合わせた答え。
#[derive(Clone, Debug)]
pub struct Combined {
    pub table: Table,
    pub groups: Vec<Group>,
    /// 組み合わせごとの知らせ（合わなかった行の数・使えなかった訳）。links と同じ順
    pub notes: Vec<Option<String>>,
}

/// 元の表に、組み合わせを順に当てる。使えない組み合わせ（列が無いなど）は飛ばして、訳を notes に書く。
pub fn apply(base: &Table, parts: &[(Link, Arc<Table>)]) -> Combined {
    let mut t = base.clone();
    let mut groups = vec![Group { label: base.name.clone(), link: None, columns: base.columns.iter().map(|c| c.name.clone()).collect() }];
    let mut notes = Vec::with_capacity(parts.len());
    for (i, (link, right)) in parts.iter().enumerate() {
        match link {
            Link::Join { left, right: rk, source } => match join(&t, right, left, rk) {
                Ok((joined, stats, added)) => {
                    t = joined;
                    notes.push((stats.unmatched > 0).then(|| {
                        format!(
                            "{} 行は {} に合う行がありません（足した列は空）",
                            crate::fmt::grouped(stats.unmatched as f64, 0),
                            source.table
                        )
                    }));
                    groups.push(Group { label: right.name.clone(), link: Some(i), columns: added });
                }
                Err(e) => notes.push(Some(e)),
            },
            Link::Append { .. } => {
                let had_origin = t.index(ORIGIN).is_some();
                match append(&t, right, &base.name) {
                    Ok(joined) => {
                        t = joined;
                        // 右にしか無い列は、元の表のまとまりの後ろへ
                        let known: Vec<String> = groups.iter().flat_map(|g| g.columns.iter().cloned()).collect();
                        let extra: Vec<String> =
                            t.columns.iter().map(|c| c.name.clone()).filter(|n| !known.contains(n) && n != ORIGIN).collect();
                        groups[0].columns.extend(extra);
                        if !had_origin {
                            groups[0].columns.push(ORIGIN.into());
                        }
                        notes.push(None);
                    }
                    Err(e) => notes.push(Some(e)),
                }
            }
        }
    }
    t.name = base.name.clone();
    Combined { table: t, groups, notes }
}

/// つなぐ列の値を、比べられる形にする（文字は字のまま、整数は 10 進の字、ほかは使えない）。
fn key_text(c: &Column, r: usize) -> Option<String> {
    match &c.data {
        Data::Text { .. } => c.text(r).map(|s| s.trim().to_string()),
        Data::Int(v) => v[r].map(|x| x.to_string()),
        Data::Bool(v) => v[r].map(|b| if b { "1" } else { "0" }.to_string()),
        Data::Float(v) => v[r].filter(|x| x.fract() == 0.0 && x.is_finite()).map(|x| (x as i64).to_string()),
        Data::Time(v) => v[r].map(crate::time::format),
    }
}

/// 右の表の、つなぐ列の値 → 最初の行。同じ値の数も返す。
fn index_of(c: &Column) -> (HashMap<String, u32>, usize) {
    let mut m: HashMap<String, u32> = HashMap::with_capacity(c.len().min(1 << 20));
    let mut dup = std::collections::HashSet::new();
    for r in 0..c.len() {
        if let Some(k) = key_text(c, r) {
            match m.entry(k) {
                std::collections::hash_map::Entry::Occupied(e) => {
                    dup.insert(e.key().clone());
                }
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(r as u32);
                }
            }
        }
    }
    (m, dup.len())
}

/// 左の行ごとの、右の行の番号（無ければ NULL）。文字の列は字の一覧ごとに 1 度だけ引く（行ごとに字を作らない）。
fn match_rows(left: &Column, index: &HashMap<String, u32>) -> Vec<u32> {
    match &left.data {
        Data::Text { dict, codes } => {
            let by_code: Vec<u32> = dict.iter().map(|s| index.get(s.trim()).copied().unwrap_or(NULL)).collect();
            codes.iter().map(|&c| if c == NULL { NULL } else { by_code[c as usize] }).collect()
        }
        _ => (0..left.len()).map(|r| key_text(left, r).and_then(|k| index.get(&k).copied()).unwrap_or(NULL)).collect(),
    }
}

/// 列から、行の番号の順に値を集める（NULL は空）。文字の辞書はそのまま使う。
pub fn take(c: &Column, rows: &[u32]) -> Column {
    fn pick<T: Copy>(v: &[Option<T>], rows: &[u32]) -> Vec<Option<T>> {
        rows.iter().map(|&r| if r == NULL { None } else { v[r as usize] }).collect()
    }
    let data = match &c.data {
        Data::Int(v) => Data::Int(pick(v, rows)),
        Data::Float(v) => Data::Float(pick(v, rows)),
        Data::Time(v) => Data::Time(pick(v, rows)),
        Data::Bool(v) => Data::Bool(pick(v, rows)),
        Data::Text { dict, codes } => {
            Data::Text { dict: dict.clone(), codes: rows.iter().map(|&r| if r == NULL { NULL } else { codes[r as usize] }).collect() }
        }
    };
    Column::new(c.name.clone(), data)
}

/// 横につなぐ。右のつなぐ列は左と同じ値なので足さない。名前がぶつかる列は「表の名前·列」にする。
/// 返すのは、つないだ表・数・足した列の名前。
pub fn join(left: &Table, right: &Table, lk: &str, rk: &str) -> Result<(Table, JoinStats, Vec<String>), String> {
    let lc = left.need(lk)?;
    let rc = right.need(rk)?;
    let (index, duplicates) = index_of(rc);
    let rows = match_rows(lc, &index);
    let matched = rows.iter().filter(|&&r| r != NULL).count();
    let stats = JoinStats { matched, unmatched: rows.len() - matched, duplicates };
    let mut columns = left.columns.clone();
    let mut added = vec![];
    for c in right.columns.iter().filter(|c| c.name != rk) {
        let mut col = take(c, &rows);
        if columns.iter().any(|x| x.name == col.name) {
            col.name = format!("{}·{}", right.name, c.name);
        }
        added.push(col.name.clone());
        columns.push(col);
    }
    let mut t = Table::new(left.name.clone(), columns);
    t.notes = left.notes.clone();
    Ok((t, stats, added))
}

/// 2 つの種類をそろえた種類（数どうしは数値、同じならそれ、ほかは文字）。
fn unify(a: Kind, b: Kind) -> Kind {
    match (a, b) {
        _ if a == b => a,
        (Kind::Int, Kind::Float) | (Kind::Float, Kind::Int) => Kind::Float,
        _ => Kind::Text,
    }
}

/// 列を種類 `k` の値で 1 行ずつ並べる係（縦につなぐときに使う）。
fn extend(out: &mut Vec<Cell>, c: Option<&Column>, n: usize) {
    match c {
        None => out.extend(std::iter::repeat_n(Cell::Null, n)),
        Some(c) => out.extend((0..c.len()).map(|r| Cell::of(c, r))),
    }
}

/// 縦につなぐときの 1 つの値。
#[derive(Clone)]
enum Cell {
    Null,
    Int(i64),
    Float(f64),
    Time(i64),
    Bool(bool),
    Text(Arc<str>),
}

impl Cell {
    fn of(c: &Column, r: usize) -> Cell {
        match &c.data {
            Data::Int(v) => v[r].map_or(Cell::Null, Cell::Int),
            Data::Float(v) => v[r].map_or(Cell::Null, Cell::Float),
            Data::Time(v) => v[r].map_or(Cell::Null, Cell::Time),
            Data::Bool(v) => v[r].map_or(Cell::Null, Cell::Bool),
            Data::Text { .. } => c.text(r).map_or(Cell::Null, |s| Cell::Text(s.clone())),
        }
    }

    fn text(&self) -> Option<String> {
        match self {
            Cell::Null => None,
            Cell::Int(x) => Some(x.to_string()),
            Cell::Float(x) => Some(crate::fmt::number(*x)),
            Cell::Time(x) => Some(crate::time::format(*x)),
            Cell::Bool(b) => Some(if *b { "はい" } else { "いいえ" }.into()),
            Cell::Text(s) => Some(s.to_string()),
        }
    }
}

fn build(k: Kind, cells: Vec<Cell>) -> Data {
    match k {
        Kind::Int => Data::Int(cells.iter().map(|c| if let Cell::Int(x) = c { Some(*x) } else { None }).collect()),
        Kind::Float => Data::Float(
            cells
                .iter()
                .map(|c| match c {
                    Cell::Float(x) => Some(*x),
                    Cell::Int(x) => Some(*x as f64),
                    _ => None,
                })
                .collect(),
        ),
        Kind::Time => Data::Time(cells.iter().map(|c| if let Cell::Time(x) = c { Some(*x) } else { None }).collect()),
        Kind::Bool => Data::Bool(cells.iter().map(|c| if let Cell::Bool(x) = c { Some(*x) } else { None }).collect()),
        Kind::Text => {
            let mut b = TextBuilder::with_capacity(cells.len());
            for c in &cells {
                b.push(c.text().as_deref());
            }
            b.finish()
        }
    }
}

/// 縦につなぐ。列は名前でそろえ（左の順・右にしか無い列は後ろ）、無い列は空。
/// 「元の表」の列が左に無ければ作り、左の行は `base_name`、右の行は右の表の名前にする。
pub fn append(left: &Table, right: &Table, base_name: &str) -> Result<Table, String> {
    let shared = right.columns.iter().filter(|c| left.index(&c.name).is_some()).count();
    if shared == 0 {
        return Err(format!("{} には同じ名前の列が無いので、縦につなげません", right.name));
    }
    let mut names: Vec<String> = left.columns.iter().map(|c| c.name.clone()).filter(|n| n != ORIGIN).collect();
    names.extend(right.columns.iter().map(|c| c.name.clone()).filter(|n| left.index(n).is_none() && n != ORIGIN));
    let n = left.rows + right.rows;
    let mut columns = Vec::with_capacity(names.len() + 1);
    for name in &names {
        let (a, b) = (left.col(name), right.col(name));
        let kind = match (a, b) {
            (Some(a), Some(b)) => unify(a.kind(), b.kind()),
            (Some(x), None) | (None, Some(x)) => x.kind(),
            (None, None) => unreachable!(),
        };
        // 種類がそろう列（片方に無い列も）は、値を作り直さずにつなぐ。文字は字の一覧を合わせ、行は番号だけ写す
        let same = |c: Option<&Column>| c.is_none_or(|c| c.kind() == kind);
        if same(a) && same(b) {
            let (ex, ey);
            let x = match a {
                Some(c) => &c.data,
                None => {
                    ex = empty(kind, left.rows);
                    &ex
                }
            };
            let y = match b {
                Some(c) => &c.data,
                None => {
                    ey = empty(kind, right.rows);
                    &ey
                }
            };
            columns.push(Column::new(name.clone(), concat(x, y)));
            continue;
        }
        let mut cells = Vec::with_capacity(n);
        extend(&mut cells, a, left.rows);
        extend(&mut cells, b, right.rows);
        columns.push(Column::new(name.clone(), build(kind, cells)));
    }
    // 元の表（左に既にあれば、その続きに右の表の名前を足す）
    let named = |name: &str, rows: usize| Data::Text { dict: vec![Arc::from(name)], codes: vec![0; rows] };
    let mine = named(&right.name, right.rows);
    let origin = match left.col(ORIGIN) {
        Some(c) => concat(&c.data, &mine),
        None => concat(&named(base_name, left.rows), &mine),
    };
    columns.push(Column::new(ORIGIN, origin));
    let mut t = Table::new(left.name.clone(), columns);
    t.notes = left.notes.clone();
    Ok(t)
}

/// 同じ種類の列どうしを下へつなぐ（文字以外）。
/// 値の無い列（rows 行）。
fn empty(k: Kind, rows: usize) -> Data {
    match k {
        Kind::Int => Data::Int(vec![None; rows]),
        Kind::Float => Data::Float(vec![None; rows]),
        Kind::Time => Data::Time(vec![None; rows]),
        Kind::Bool => Data::Bool(vec![None; rows]),
        Kind::Text => Data::Text { dict: vec![], codes: vec![NULL; rows] },
    }
}

/// 同じ種類の列を上下につなぐ。文字は右の字を左の一覧へ合わせ（同じ字は同じ番号）、行は番号を付け替えるだけ。
fn concat(a: &Data, b: &Data) -> Data {
    match (a, b) {
        (Data::Text { dict: da, codes: ca }, Data::Text { dict: db, codes: cb }) => {
            let mut dict = da.clone();
            let mut at: HashMap<&str, u32> = da.iter().enumerate().map(|(i, s)| (&**s, i as u32)).collect();
            let remap: Vec<u32> = db
                .iter()
                .map(|s| {
                    *at.entry(&**s).or_insert_with(|| {
                        dict.push(s.clone());
                        (dict.len() - 1) as u32
                    })
                })
                .collect();
            let mut codes = Vec::with_capacity(ca.len() + cb.len());
            codes.extend_from_slice(ca);
            codes.extend(cb.iter().map(|&c| if c == NULL { NULL } else { remap[c as usize] }));
            Data::Text { dict, codes }
        }
        (Data::Int(x), Data::Int(y)) => Data::Int([x.as_slice(), y].concat()),
        (Data::Float(x), Data::Float(y)) => Data::Float([x.as_slice(), y].concat()),
        (Data::Time(x), Data::Time(y)) => Data::Time([x.as_slice(), y].concat()),
        (Data::Bool(x), Data::Bool(y)) => Data::Bool([x.as_slice(), y].concat()),
        _ => unreachable!("concat は同じ種類の列だけ"),
    }
}

/// つなぐ列の候補（左の列・右の列・合う割合）。
#[derive(Clone, Debug, PartialEq)]
pub struct KeyGuess {
    pub left: String,
    pub right: String,
    /// 左の値（種類）のうち、右にもある割合（0〜1）
    pub overlap: f64,
    /// 右の列の値がほぼ全部違う（マスタのつなぐ列らしい）
    pub unique: bool,
    /// 左の列の値の種類の数（多いほど行を細かく見分ける列。同点ならこちら）
    pub values: usize,
}

/// 候補を良い順に（合う割合が高い・名前が同じ・右の値が重ならない）。合う割合が 0 の組は出さない。
pub fn guess_keys(left: &Table, right: &Table) -> Vec<KeyGuess> {
    let keyable = |c: &&Column| matches!(c.kind(), Kind::Text | Kind::Int);
    let mut out = vec![];
    for rc in right.columns.iter().filter(keyable) {
        let (index, dup) = index_of(rc);
        if index.is_empty() {
            continue;
        }
        let unique = dup * 20 <= index.len();
        for lc in left.columns.iter().filter(keyable) {
            let values = distinct_keys(lc, 5_000);
            if values.is_empty() {
                continue;
            }
            let hit = values.iter().filter(|v| index.contains_key(v.as_str())).count();
            if hit == 0 {
                continue;
            }
            out.push(KeyGuess {
                left: lc.name.clone(),
                right: rc.name.clone(),
                overlap: hit as f64 / values.len() as f64,
                unique,
                values: values.len(),
            });
        }
    }
    let score = |g: &KeyGuess| g.overlap + if g.left == g.right { 0.3 } else { 0.0 } + if g.unique { 0.2 } else { 0.0 };
    out.sort_by(|a, b| score(b).total_cmp(&score(a)).then(b.values.cmp(&a.values)));
    out
}

/// 列の値の種類（上限まで）。
fn distinct_keys(c: &Column, cap: usize) -> Vec<String> {
    match &c.data {
        Data::Text { dict, .. } => dict.iter().take(cap).map(|s| s.trim().to_string()).collect(),
        _ => {
            let mut seen = std::collections::HashSet::new();
            for r in 0..c.len() {
                if let Some(k) = key_text(c, r) {
                    seen.insert(k);
                    if seen.len() >= cap {
                        break;
                    }
                }
            }
            seen.into_iter().collect()
        }
    }
}

/// 縦につなぐのに向くか（右の列のうち、左にも同じ名前がある割合）。
pub fn append_fit(left: &Table, right: &Table) -> f64 {
    let cols: Vec<&Column> = right.columns.iter().filter(|c| c.name != ORIGIN).collect();
    if cols.is_empty() {
        return 0.0;
    }
    cols.iter().filter(|c| left.index(&c.name).is_some()).count() as f64 / cols.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn text(name: &str, v: &[Option<&str>]) -> Column {
        let mut b = TextBuilder::default();
        v.iter().for_each(|s| b.push(*s));
        Column::new(name, b.finish())
    }

    fn work() -> Table {
        Table::new(
            "作業実績",
            vec![
                text("設備", &[Some("SL1"), Some("CR1"), Some("SL1"), None, Some("XX9")]),
                text("工程", &[Some("スリット"), Some("冷間圧延"), Some("スリット"), Some("焼鈍"), Some("焼鈍")]),
                Column::new("重量kg", Data::Int(vec![Some(100), Some(200), Some(300), Some(400), Some(500)])),
            ],
        )
    }

    fn master() -> Table {
        Table::new(
            "設備マスタ",
            vec![
                text("設備", &[Some("SL1"), Some("CR1"), Some("SL1")]),
                text("工程", &[Some("スリット"), Some("冷間圧延"), Some("ちがう")]),
                Column::new("能力", Data::Float(vec![Some(8.0), Some(9.5), Some(1.0)])),
            ],
        )
    }

    fn src(table: &str) -> SourceRef {
        SourceRef { path: PathBuf::from("line.sqlite3"), table: table.into() }
    }

    #[test]
    fn joining_adds_the_master_columns_by_key() {
        let (t, stats, added) = join(&work(), &master(), "設備", "設備").unwrap();
        assert_eq!(t.rows, 5, "行は増えない（右に同じ値が 2 行あっても最初の 1 行）");
        assert_eq!(added, vec!["設備マスタ·工程", "能力"], "つなぐ列は足さず、名前がぶつかる列は表の名前を付ける");
        assert_eq!(stats, JoinStats { matched: 3, unmatched: 2, duplicates: 1 });
        let cap = t.col("能力").unwrap();
        assert_eq!((0..5).map(|r| cap.num(r)).collect::<Vec<_>>(), vec![Some(8.0), Some(9.5), Some(8.0), None, None]);
        assert_eq!(t.col("設備マスタ·工程").unwrap().text(1).map(|s| &**s), Some("冷間圧延"));
    }

    #[test]
    fn whole_numbers_join_with_text_keys() {
        let left = Table::new("a", vec![Column::new("号機", Data::Int(vec![Some(1), Some(2), None]))]);
        let right = Table::new("b", vec![text("号機", &[Some(" 2 "), Some("1")]), text("名", &[Some("二"), Some("一")])]);
        let (t, s, _) = join(&left, &right, "号機", "号機").unwrap();
        assert_eq!(s.matched, 2);
        let c = t.col("名").unwrap();
        assert_eq!((0..3).map(|r| c.text(r).map(|s| s.to_string())).collect::<Vec<_>>(), vec![Some("一".into()), Some("二".into()), None]);
    }

    #[test]
    fn appending_lines_up_columns_by_name() {
        let a = work();
        let b = Table::new(
            "11月",
            vec![Column::new("重量kg", Data::Float(vec![Some(1.5)])), text("設備", &[Some("TL1")]), text("備考", &[Some("新")])],
        );
        let t = append(&a, &b, "作業実績").unwrap();
        assert_eq!(t.rows, 6);
        let names: Vec<_> = t.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["設備", "工程", "重量kg", "備考", ORIGIN]);
        assert_eq!(t.col("重量kg").unwrap().kind(), Kind::Float, "整数と数値は数値にそろえる");
        assert_eq!(t.col("重量kg").unwrap().num(5), Some(1.5));
        assert!(t.col("工程").unwrap().is_null(5), "右に無い列は空");
        assert!(t.col("備考").unwrap().is_null(0), "左に無い列は空");
        let o = t.col(ORIGIN).unwrap();
        assert_eq!((o.text(0).map(|s| &**s), o.text(5).map(|s| &**s)), (Some("作業実績"), Some("11月")));
        // もう 1 つつなぐと、元の表の列は伸びる（2 つにならない）
        let t2 = append(&t, &b, "作業実績").unwrap();
        assert_eq!(t2.columns.iter().filter(|c| c.name == ORIGIN).count(), 1);
        assert_eq!(t2.col(ORIGIN).unwrap().text(5).map(|s| &**s), Some("11月"));
        let no = Table::new("x", vec![text("別", &[Some("a")])]);
        assert!(append(&a, &no, "作業実績").is_err(), "同じ名前の列が無ければつながない");
    }

    #[test]
    fn apply_groups_columns_by_where_they_came_from() {
        let parts = vec![
            (Link::Join { source: src("設備マスタ"), left: "設備".into(), right: "設備".into() }, Arc::new(master())),
            (Link::Join { source: src("無い"), left: "無い列".into(), right: "設備".into() }, Arc::new(master())),
        ];
        let c = apply(&work(), &parts);
        assert_eq!(c.groups.len(), 2);
        assert_eq!(c.groups[1].columns, vec!["設備マスタ·工程", "能力"]);
        assert_eq!(c.groups[1].link, Some(0));
        assert!(c.notes[0].as_deref().unwrap().contains("2 行"), "{:?}", c.notes);
        assert!(c.notes[1].as_deref().unwrap().contains("無い列"), "使えない組み合わせは訳を言って飛ばす");
        assert_eq!(c.table.name, "作業実績");
    }

    #[test]
    fn the_matching_column_is_guessed_first() {
        // マスタらしい表（つなぐ列の値が重ならない）
        let m = Table::new(
            "設備マスタ",
            vec![
                text("設備", &[Some("SL1"), Some("CR1"), Some("TL1"), Some("SL2")]),
                text("工程", &[Some("スリット"), Some("冷間圧延"), Some("テンションレベラー"), Some("スリット")]),
            ],
        );
        let mut w = work();
        w.columns[0] = text("設備", &[Some("SL1"), Some("CR1"), Some("SL2"), None, Some("TL1")]);
        let g = guess_keys(&w, &m);
        assert_eq!((g[0].left.as_str(), g[0].right.as_str()), ("設備", "設備"));
        assert!(g[0].overlap > 0.99);
        assert!(append_fit(&work(), &master()) > 0.5);
    }
}
