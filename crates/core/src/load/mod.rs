//! ファイルを読む（Parquet・SQLite）。どちらも `table::Table`（列の型をそろえた表）にする。
//!
//! - `inspect`: 中の表と列の名前・行の数だけを見る（速い。左の「データ」の欄と、表を選ぶ所）。
//! - `load`: 表を 1 つ全部読む（集計に使う）。

mod parquet;
mod sqlite;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::table::Table;

/// ファイルの種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Parquet,
    Sqlite,
}

impl SourceKind {
    pub fn label(self) -> &'static str {
        match self {
            SourceKind::Parquet => "Parquet",
            SourceKind::Sqlite => "SQLite",
        }
    }
}

/// 表 1 つの名前と形（読む前に見る）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TableInfo {
    pub name: String,
    /// 行の数（ビューなど数えられないときは None）
    pub rows: Option<u64>,
    /// 列の名前と、ファイルに書かれた型の字
    pub columns: Vec<(String, String)>,
}

/// ファイル 1 つ（中の表の一覧）。
#[derive(Clone, Debug)]
pub struct SourceInfo {
    pub path: PathBuf,
    pub kind: SourceKind,
    pub tables: Vec<TableInfo>,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
}

/// 開ける拡張子（ファイルを開く窓の絞り込み・ドロップの見分け）。
pub const EXTENSIONS: [&str; 8] = ["parquet", "pq", "parq", "sqlite", "sqlite3", "db", "db3", "s3db"];

/// ファイルの種類を、頭の字（PAR1・SQLite format 3）で見分ける。読めなければ拡張子で。
pub fn kind_of(path: &Path) -> Option<SourceKind> {
    use std::io::Read;
    let mut head = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open(path) {
        if f.read_exact(&mut head).is_ok() {
            if &head[..4] == b"PAR1" {
                return Some(SourceKind::Parquet);
            }
            if &head[..15] == b"SQLite format 3" {
                return Some(SourceKind::Sqlite);
            }
        }
    }
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    match ext.as_str() {
        "parquet" | "pq" | "parq" => Some(SourceKind::Parquet),
        "sqlite" | "sqlite3" | "db" | "db3" | "s3db" => Some(SourceKind::Sqlite),
        _ => None,
    }
}

fn not_supported(path: &Path) -> String {
    format!("{} は Parquet・SQLite のファイルとして読めません（拡張子 .parquet・.sqlite3・.db など）", path.display())
}

/// 中の表の一覧を見る。
pub fn inspect(path: &Path) -> Result<SourceInfo, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{} を開けません: {e}", path.display()))?;
    let kind = kind_of(path).ok_or_else(|| not_supported(path))?;
    let tables = match kind {
        SourceKind::Parquet => vec![parquet::inspect(path)?],
        SourceKind::Sqlite => sqlite::inspect(path)?,
    };
    Ok(SourceInfo { path: path.to_path_buf(), kind, tables, bytes: meta.len(), modified: meta.modified().ok() })
}

/// 表を 1 つ全部読む（Parquet は表が 1 つなので名前を見ない）。
pub fn load(path: &Path, table: &str) -> Result<Table, String> {
    let kind = kind_of(path).ok_or_else(|| not_supported(path))?;
    let mut t = match kind {
        SourceKind::Parquet => parquet::load(path)?,
        SourceKind::Sqlite => sqlite::load(path, table)?,
    };
    for c in &mut t.columns {
        crate::table::promote_time(c);
    }
    Ok(t)
}

/// Parquet の表の名前（ファイル名から拡張子を除いた物）。
pub fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "データ".into())
}

/// ファイルの最終更新（変わったら読み直すための印）。
pub fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Kind;

    #[test]
    fn both_formats_read_into_the_same_table() {
        let dir = std::env::temp_dir().join(format!("gb-load-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("line.sqlite3");
        let pq = dir.join("作業実績.parquet");
        crate::sample::write_sqlite(&db, 400, crate::time::parse("2026-10-02 12:00").unwrap()).unwrap();
        crate::sample::write_parquet(&pq, 400, crate::time::parse("2026-10-02 12:00").unwrap()).unwrap();

        let a = inspect(&db).unwrap();
        assert_eq!(a.kind, SourceKind::Sqlite);
        assert!(a.tables.iter().any(|t| t.name == crate::sample::TABLE && t.rows == Some(400)));
        let b = inspect(&pq).unwrap();
        assert_eq!(b.kind, SourceKind::Parquet);
        assert_eq!(b.tables[0].rows, Some(400));

        let s = load(&db, crate::sample::TABLE).unwrap();
        let p = load(&pq, "").unwrap();
        assert_eq!(s.rows, 400);
        assert_eq!(p.rows, 400);
        for c in &s.columns {
            let q = p.col(&c.name).unwrap_or_else(|| panic!("Parquet に列 {} が無い", c.name));
            assert_eq!(c.kind(), q.kind(), "列 {} の種類", c.name);
            for r in [0, 17, 399] {
                assert_eq!(c.num(r), q.num(r), "列 {} の {r} 行", c.name);
                assert_eq!(c.text(r), q.text(r), "列 {} の {r} 行", c.name);
            }
        }
        assert_eq!(s.col("開始日時").unwrap().kind(), Kind::Time, "SQLite の日時の字は日時の列になる");
        assert!(inspect(&dir.join("無い.parquet")).is_err());
        std::fs::write(dir.join("x.txt"), "abc").unwrap();
        assert!(inspect(&dir.join("x.txt")).unwrap_err().contains("読めません"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
