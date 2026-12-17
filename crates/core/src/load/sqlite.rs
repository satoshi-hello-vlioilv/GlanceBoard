//! SQLite を読む（読むだけで開く。書き手が使っている共有のファイルでも止めない）。
//!
//! SQLite の列は行ごとに値の型が違ってよいので、列ごとに「整数 → 数値 → 文字」と広げながら集める。
//! 宣言の型が日時（DATE・TIME・TIMESTAMP を含む）で、値が UNIX 秒に見える整数の列は日時にする。

use super::TableInfo;
use crate::table::{Column, Data, Table, TextBuilder};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

fn open(path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let c = Connection::open_with_flags(path, flags).map_err(|e| format!("{} を SQLite として開けません: {e}", path.display()))?;
    // 書き手が錠を持っていても、少し待って読む
    let _ = c.busy_timeout(std::time::Duration::from_secs(5));
    Ok(c)
}

/// 名前を SQL の中に書ける形にする（"" で囲み、中の " は 2 つにする）。
pub fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub fn inspect(path: &Path) -> Result<Vec<TableInfo>, String> {
    let c = open(path)?;
    let mut st = c
        .prepare("SELECT name, type FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY type, name")
        .map_err(|e| format!("{} の表の一覧を読めません: {e}", path.display()))?;
    let names: Vec<(String, String)> =
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.filter_map(Result::ok).collect();
    let mut out = vec![];
    for (name, ty) in names {
        let mut cols = vec![];
        if let Ok(mut p) = c.prepare(&format!("PRAGMA table_info({})", quote(&name))) {
            if let Ok(rows) = p.query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2).unwrap_or_default()))) {
                cols = rows.filter_map(Result::ok).collect();
            }
        }
        // ビューは数えると重いことがあるので数えない
        let rows = if ty == "table" {
            c.query_row(&format!("SELECT count(*) FROM {}", quote(&name)), [], |r| r.get::<_, i64>(0)).ok().map(|n| n.max(0) as u64)
        } else {
            None
        };
        out.push(TableInfo { name, rows, columns: cols });
    }
    if out.is_empty() {
        return Err(format!("{} に表がありません", path.display()));
    }
    Ok(out)
}

/// 列を集める係（値を見ながら広げる）。
enum Acc {
    /// まだ値を見ていない（値なしの数）
    Empty(usize),
    Int(Vec<Option<i64>>),
    Float(Vec<Option<f64>>),
    Text(Vec<Option<String>>),
}

impl Acc {
    fn nulls(&self) -> usize {
        match self {
            Acc::Empty(n) => *n,
            _ => 0,
        }
    }

    fn push(&mut self, v: ValueRef<'_>) {
        match (&mut *self, v) {
            (Acc::Empty(n), ValueRef::Null) => *n += 1,
            (Acc::Int(x), ValueRef::Null) => x.push(None),
            (Acc::Float(x), ValueRef::Null) => x.push(None),
            (Acc::Text(x), ValueRef::Null) => x.push(None),
            (Acc::Int(x), ValueRef::Integer(i)) => x.push(Some(i)),
            (Acc::Float(x), ValueRef::Integer(i)) => x.push(Some(i as f64)),
            (Acc::Float(x), ValueRef::Real(f)) => x.push(Some(f)),
            (Acc::Text(x), v) => x.push(Some(text_of(v))),
            (Acc::Empty(_), v) => {
                let n = self.nulls();
                *self = match v {
                    ValueRef::Integer(_) => Acc::Int(vec![None; n]),
                    ValueRef::Real(_) => Acc::Float(vec![None; n]),
                    _ => Acc::Text(vec![None; n]),
                };
                self.push(v);
            }
            (Acc::Int(x), v @ ValueRef::Real(_)) => {
                *self = Acc::Float(x.iter().map(|o| o.map(|i| i as f64)).collect());
                self.push(v);
            }
            (Acc::Int(x), v) => {
                *self = Acc::Text(x.iter().map(|o| o.map(|i| i.to_string())).collect());
                self.push(v);
            }
            (Acc::Float(x), v) => {
                *self = Acc::Text(x.iter().map(|o| o.map(|f| f.to_string())).collect());
                self.push(v);
            }
        }
    }

    fn finish(self, decl: &str) -> Data {
        match self {
            Acc::Empty(n) => Data::Text { dict: vec![], codes: vec![crate::table::NULL; n] },
            Acc::Int(v) if looks_like_time(decl) && v.iter().flatten().all(|&s| (946_684_800..4_102_444_800).contains(&s)) => {
                Data::Time(v.into_iter().map(|o| o.map(|s| crate::time::utc_to_local(s * 1000))).collect())
            }
            Acc::Int(v) if decl.to_ascii_uppercase().contains("BOOL") && v.iter().flatten().all(|&x| x == 0 || x == 1) => {
                Data::Bool(v.into_iter().map(|o| o.map(|x| x == 1)).collect())
            }
            Acc::Int(v) => Data::Int(v),
            Acc::Float(v) => Data::Float(v),
            Acc::Text(v) => {
                let mut b = TextBuilder::with_capacity(v.len());
                v.iter().for_each(|s| b.push(s.as_deref()));
                b.finish()
            }
        }
    }
}

fn looks_like_time(decl: &str) -> bool {
    let d = decl.to_ascii_uppercase();
    d.contains("DATE") || d.contains("TIME")
}

fn text_of(v: ValueRef<'_>) -> String {
    match v {
        ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
        ValueRef::Integer(i) => i.to_string(),
        ValueRef::Real(f) => f.to_string(),
        ValueRef::Blob(b) => format!("<バイナリ {} バイト>", b.len()),
        ValueRef::Null => String::new(),
    }
}

pub fn load(path: &Path, table: &str) -> Result<Table, String> {
    let c = open(path)?;
    let mut st = c.prepare(&format!("SELECT * FROM {}", quote(table))).map_err(|e| format!("表「{table}」を読めません: {e}"))?;
    let names: Vec<String> = st.column_names().into_iter().map(str::to_string).collect();
    let decls: Vec<String> = st.columns().iter().map(|c| c.decl_type().unwrap_or_default().to_string()).collect();
    let mut accs: Vec<Acc> = names.iter().map(|_| Acc::Empty(0)).collect();
    let mut rows = st.query([]).map_err(|e| format!("表「{table}」を読めません: {e}"))?;
    while let Some(r) = rows.next().map_err(|e| format!("表「{table}」の途中が読めません: {e}"))? {
        for (i, a) in accs.iter_mut().enumerate() {
            a.push(r.get_ref(i).unwrap_or(ValueRef::Null));
        }
    }
    let columns = names.into_iter().zip(accs).zip(decls).map(|((n, a), d)| Column::new(n, a.finish(&d))).collect();
    Ok(Table::new(table, columns))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Kind;

    #[test]
    fn mixed_cells_widen_the_column() {
        let dir = std::env::temp_dir().join(format!("gb-sqlite-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("mix.db");
        let _ = std::fs::remove_file(&p);
        let c = Connection::open(&p).unwrap();
        c.execute_batch(
            "CREATE TABLE t(a, b, c, d TIMESTAMP, \"e \"\"q\"\"\");
             INSERT INTO t VALUES (NULL, 1, 1, 1790000000, 'x');
             INSERT INTO t VALUES (2, 2.5, 'x', 1790003600, NULL);
             INSERT INTO t VALUES (3, NULL, NULL, NULL, 'y');",
        )
        .unwrap();
        drop(c);
        let t = load(&p, "t").unwrap();
        assert_eq!(t.rows, 3);
        assert_eq!(t.col("a").unwrap().kind(), Kind::Int);
        assert_eq!(t.col("a").unwrap().num(0), None);
        assert_eq!(t.col("b").unwrap().kind(), Kind::Float);
        assert_eq!(t.col("c").unwrap().kind(), Kind::Text, "数と字が混ざれば文字");
        assert_eq!(t.col("c").unwrap().text(0).map(|s| &**s), Some("1"));
        assert_eq!(t.col("d").unwrap().kind(), Kind::Time, "宣言が日時で UNIX 秒の整数");
        assert_eq!(t.col("e \"q\"").unwrap().kind(), Kind::Text, "引用符を含む列の名前");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
