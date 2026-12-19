//! GlanceBoard の中身（窓に依らない）。
//!
//! 流れ: ファイル（Parquet・SQLite）→ `load`（列の型をそろえた表 `table::Table`）→ `profile`（列の性質）
//! → `board`（ボードとパネルの定義）・`suggest`（表の形から最初のボードを組む）→ `eval`（パネルごとの答え）。
//! 集計は `query`（絞る・数える・まとめる）、時刻は `time`、数の字は `fmt`、覚えは `store`、見本のデータは `sample`。
//! いくつもの表を組み合わせる（横につなぐ・縦につなぐ）のは `combine`。列をパネルのどこへ入れるか（受け口）は `slot`。
//! ボードの変更の歴史（元に戻す・やり直す）は `history`。

pub mod board;
pub mod combine;
pub mod eval;
pub mod fmt;
pub mod gantt;
pub mod history;
pub mod layout;
pub mod load;
pub mod profile;
pub mod query;
pub mod sample;
pub mod slot;
pub mod store;
pub mod suggest;
pub mod table;
pub mod time;
