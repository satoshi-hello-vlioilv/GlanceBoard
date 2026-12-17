//! 列の型をそろえた表（読み込んだ後は、どのファイルから来ても同じ形）。
//!
//! 文字の列は辞書（同じ字は 1 度だけ持ち、行は番号で指す）にする。まとめる（group by）ときは番号で数えるので速く、
//! 同じ字が多い工場のデータ（設備名・合金・区分）ではメモリも少ない。日時は「壁の時計の時刻」を 1970 年からの ms で持つ
//! （時差の換算はしない。読み込むときに、時差つきの時刻だけこの PC の時刻へ直す）。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// 文字の列で値が無い（NULL）印。
pub const NULL: u32 = u32::MAX;

/// 列の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Int,
    Float,
    Text,
    Time,
    Bool,
}

impl Kind {
    /// 数として足したり平均したりできる種類か。
    pub fn is_numeric(self) -> bool {
        matches!(self, Kind::Int | Kind::Float)
    }

    /// 画面に出す名前。
    pub fn label(self) -> &'static str {
        match self {
            Kind::Int => "整数",
            Kind::Float => "数値",
            Kind::Text => "文字",
            Kind::Time => "日時",
            Kind::Bool => "はい/いいえ",
        }
    }
}

/// 列の中身。
#[derive(Clone, Debug)]
pub enum Data {
    Int(Vec<Option<i64>>),
    Float(Vec<Option<f64>>),
    /// dict: 字の一覧・codes: 行ごとの字の番号（NULL は値なし）
    Text {
        dict: Vec<Arc<str>>,
        codes: Vec<u32>,
    },
    /// 壁の時計の時刻（1970-01-01 00:00 からの ms）
    Time(Vec<Option<i64>>),
    Bool(Vec<Option<bool>>),
}

/// 列 1 つ。
#[derive(Clone, Debug)]
pub struct Column {
    pub name: String,
    pub data: Data,
}

impl Column {
    pub fn new(name: impl Into<String>, data: Data) -> Self {
        Column { name: name.into(), data }
    }

    pub fn kind(&self) -> Kind {
        match self.data {
            Data::Int(_) => Kind::Int,
            Data::Float(_) => Kind::Float,
            Data::Text { .. } => Kind::Text,
            Data::Time(_) => Kind::Time,
            Data::Bool(_) => Kind::Bool,
        }
    }

    pub fn len(&self) -> usize {
        match &self.data {
            Data::Int(v) | Data::Time(v) => v.len(),
            Data::Float(v) => v.len(),
            Data::Text { codes, .. } => codes.len(),
            Data::Bool(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_null(&self, r: usize) -> bool {
        match &self.data {
            Data::Int(v) | Data::Time(v) => v[r].is_none(),
            Data::Float(v) => v[r].is_none_or(f64::is_nan),
            Data::Text { codes, .. } => codes[r] == NULL,
            Data::Bool(v) => v[r].is_none(),
        }
    }

    /// 数としての値（整数・数値・日時〈ms〉・はい/いいえ〈1/0〉）。文字の列と値なしは None。
    pub fn num(&self, r: usize) -> Option<f64> {
        match &self.data {
            Data::Int(v) | Data::Time(v) => v[r].map(|x| x as f64),
            Data::Float(v) => v[r].filter(|x| !x.is_nan()),
            Data::Bool(v) => v[r].map(|b| if b { 1.0 } else { 0.0 }),
            Data::Text { .. } => None,
        }
    }

    /// 文字の列の字（ほかの種類は None）。
    pub fn text(&self, r: usize) -> Option<&Arc<str>> {
        match &self.data {
            Data::Text { dict, codes } => dict.get(codes[r] as usize),
            _ => None,
        }
    }

    /// 日時の列の値（ms）。
    pub fn time(&self, r: usize) -> Option<i64> {
        match &self.data {
            Data::Time(v) => v[r],
            _ => None,
        }
    }
}

/// 表 1 つ（読み込んだファイルの 1 つの表）。
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
    pub rows: usize,
    /// 読めなかった列など、利用者に知らせること
    pub notes: Vec<String>,
}

impl Table {
    pub fn new(name: impl Into<String>, columns: Vec<Column>) -> Self {
        let rows = columns.first().map(Column::len).unwrap_or(0);
        debug_assert!(columns.iter().all(|c| c.len() == rows), "列の長さがそろっていません");
        Table { name: name.into(), columns, rows, notes: vec![] }
    }

    pub fn index(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.name == name)
    }

    pub fn col(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.name == name)
    }

    /// 名前の列（無ければ、利用者に伝わる字の Err）。
    pub fn need(&self, name: &str) -> Result<&Column, String> {
        self.col(name).ok_or_else(|| format!("列「{name}」が表「{}」にありません", self.name))
    }

    /// 日時の列の名前（左から）。
    pub fn time_columns(&self) -> impl Iterator<Item = &str> {
        self.columns.iter().filter(|c| c.kind() == Kind::Time).map(|c| c.name.as_str())
    }
}

/// 文字の列を作る係（同じ字は辞書の同じ番号）。
#[derive(Default)]
pub struct TextBuilder {
    map: HashMap<Arc<str>, u32>,
    dict: Vec<Arc<str>>,
    codes: Vec<u32>,
}

impl TextBuilder {
    pub fn with_capacity(n: usize) -> Self {
        TextBuilder { codes: Vec::with_capacity(n), ..Default::default() }
    }

    pub fn push(&mut self, s: Option<&str>) {
        let code = match s {
            None => NULL,
            Some(s) => match self.map.get(s) {
                Some(&c) => c,
                None => {
                    let a: Arc<str> = Arc::from(s);
                    let c = self.dict.len() as u32;
                    self.dict.push(a.clone());
                    self.map.insert(a, c);
                    c
                }
            },
        };
        self.codes.push(code);
    }

    pub fn len(&self) -> usize {
        self.codes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.codes.is_empty()
    }

    pub fn finish(self) -> Data {
        Data::Text { dict: self.dict, codes: self.codes }
    }
}

/// 文字の列の字をすべて日時と読めるなら、日時の列に替える（読み込みの後で 1 度。辞書の字だけを見るので速い）。
/// 字の 95% 以上が日時と読めるときだけ替え、読めない字の行は値なしにする。
pub fn promote_time(col: &mut Column) {
    let Data::Text { dict, codes } = &col.data else { return };
    if dict.is_empty() {
        return;
    }
    let parsed: Vec<Option<i64>> = dict.iter().map(|s| crate::time::parse(s)).collect();
    let ok = parsed.iter().filter(|p| p.is_some()).count();
    if ok * 100 < dict.len() * 95 {
        return;
    }
    let v = codes.iter().map(|&c| if c == NULL { None } else { parsed[c as usize] }).collect();
    col.data = Data::Time(v);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_text_shares_one_entry() {
        let mut b = TextBuilder::default();
        for s in [Some("CR1"), Some("SL2"), None, Some("CR1")] {
            b.push(s);
        }
        let c = Column::new("設備", b.finish());
        let Data::Text { dict, codes } = &c.data else { panic!() };
        assert_eq!(dict.len(), 2);
        assert_eq!(codes, &vec![0, 1, NULL, 0]);
        assert!(c.is_null(2));
        assert_eq!(c.text(3).map(|s| &**s), Some("CR1"));
    }

    #[test]
    fn text_that_reads_as_time_becomes_time() {
        let mut b = TextBuilder::default();
        for s in [Some("2026-10-02 08:15:00"), Some("2026/10/03 09:00"), None] {
            b.push(s);
        }
        let mut c = Column::new("開始", b.finish());
        promote_time(&mut c);
        assert_eq!(c.kind(), Kind::Time);
        assert!(c.time(0).is_some() && c.time(2).is_none());

        let mut b = TextBuilder::default();
        for s in ["2026-10-02", "CR1", "SL2"] {
            b.push(Some(s));
        }
        let mut c = Column::new("設備", b.finish());
        promote_time(&mut c);
        assert_eq!(c.kind(), Kind::Text, "読めない字が多い列は文字のまま");
    }
}
