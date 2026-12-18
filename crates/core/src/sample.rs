//! 見本のデータ（仕上の工程の作業実績）。すべて作り物で、実在の会社・設備・ラインとは関係ありません。
//! 初めての人が「見本で試す」で開く物・試験・撮影の道具が使う。
//! 乱数は決まった種から作るので、毎回同じ表になる。

use crate::table::{Column, Data, Table, TextBuilder};
use crate::time::{HOUR, MIN, format};
use std::path::Path;
use std::sync::Arc;

/// 見本の表の名前。
pub const TABLE: &str = "作業実績";

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[((self.next() * xs.len() as f64) as usize).min(xs.len() - 1)]
    }
}

/// 設備・工程・1 回の作業の分（おおよそ）。
const LINES: [(&str, &str, i64); 8] = [
    ("CR1", "冷間圧延", 95),
    ("CR2", "冷間圧延", 110),
    ("SL1", "スリット", 45),
    ("SL2", "スリット", 50),
    ("SL3", "スリット", 40),
    ("ANF1", "焼鈍", 600),
    ("ANF2", "焼鈍", 660),
    ("TL1", "テンションレベラー", 70),
];
const ALLOYS: [&str; 5] = ["A1050", "A1100", "A3004", "A5052", "A8079"];
const DEFECTS: [(&str, f64); 5] = [("キズ", 0.05), ("汚れ", 0.035), ("寸法外れ", 0.02), ("穴", 0.008), ("なし", 1.0)];

/// 見本の表（n 行・end に終わる約 120 日）。
pub fn table(n: usize, end: i64) -> Table {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let span = 120 * 24 * HOUR;
    let mut starts: Vec<i64> = (0..n).map(|_| end - (rng.next() * span as f64) as i64).collect();
    starts.sort_unstable();
    let (mut lot, mut st, mut fin, mut eq, mut step, mut alloy) =
        (TextBuilder::default(), vec![], vec![], TextBuilder::default(), TextBuilder::default(), TextBuilder::default());
    let (mut thick, mut width, mut weight, mut shift, mut defect, mut good) =
        (vec![], vec![], vec![], TextBuilder::default(), TextBuilder::default(), vec![]);
    for (i, s) in starts.into_iter().enumerate() {
        let s = s / MIN * MIN;
        let &(name, proc_, mins) = rng.pick(&LINES);
        // 新しい設備（SL3）は後半から動き出し、TL1 はときどき止まる
        let a = *rng.pick(&ALLOYS);
        let t = (0.006 + rng.next() * rng.next() * 2.0 * 1000.0).round() / 1000.0;
        let w = [1020, 1250, 1270, 1540][(rng.next() * 4.0) as usize % 4];
        // 重さは板厚と幅に沿う（長さはまちまち）。散布図で「厚いほど重い」が見える作り物
        let kg = ((600.0 + rng.next() * 2600.0) * (0.5 + t) * w as f64 / 1270.0).round();
        let dur = (mins as f64 * (0.7 + rng.next() * 0.6)) as i64 * MIN;
        let r = rng.next();
        let mut acc = 0.0;
        let mut d = "なし";
        for (k, p) in DEFECTS {
            acc += p * if name == "SL2" { 1.8 } else { 1.0 };
            if r < acc {
                d = k;
                break;
            }
        }
        let h = crate::time::to_naive(s).time().format("%H").to_string().parse::<u32>().unwrap_or(0);
        lot.push(Some(&format!("L26-{:06}", 100_000 + i * 7 % 900_000)));
        st.push(Some(s));
        // 終わりの時刻は、いま炉の中（焼鈍の最後の数件）だけ書かれていない
        fin.push(if s + dur > end { None } else { Some(s + dur) });
        eq.push(Some(name));
        step.push(Some(proc_));
        alloy.push(Some(a));
        thick.push(Some(t));
        width.push(Some(w));
        weight.push(if rng.next() < 0.01 { None } else { Some(kg) });
        shift.push(Some(match h {
            6..=13 => "1直",
            14..=21 => "2直",
            _ => "3直",
        }));
        defect.push(Some(d));
        good.push(Some(d == "なし"));
    }
    Table::new(
        TABLE,
        vec![
            Column::new("ロット番号", lot.finish()),
            Column::new("開始日時", Data::Time(st)),
            Column::new("終了日時", Data::Time(fin)),
            Column::new("設備", eq.finish()),
            Column::new("工程", step.finish()),
            Column::new("合金", alloy.finish()),
            Column::new("板厚mm", Data::Float(thick)),
            Column::new("幅mm", Data::Int(width)),
            Column::new("重量kg", Data::Float(weight)),
            Column::new("直", shift.finish()),
            Column::new("不良区分", defect.finish()),
            Column::new("良品", Data::Bool(good)),
        ],
    )
}

fn sql_type(d: &Data) -> &'static str {
    match d {
        Data::Int(_) => "INTEGER",
        Data::Float(_) => "REAL",
        Data::Text { .. } => "TEXT",
        Data::Time(_) => "TEXT",
        Data::Bool(_) => "BOOLEAN",
    }
}

/// 見本を SQLite に書く（日時は「2026-10-02 08:15:00」の字。工場のファイルでよくある形）。設備の一覧の表も足す。
pub fn write_sqlite(path: &Path, n: usize, end: i64) -> Result<(), String> {
    let t = table(n, end);
    let _ = std::fs::remove_file(path);
    let mut c = rusqlite::Connection::open(path).map_err(|e| e.to_string())?;
    let cols: Vec<String> = t.columns.iter().map(|c| format!("\"{}\" {}", c.name, sql_type(&c.data))).collect();
    c.execute_batch(&format!("CREATE TABLE \"{TABLE}\" ({});", cols.join(", "))).map_err(|e| e.to_string())?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    {
        let marks = vec!["?"; t.columns.len()].join(",");
        let mut st = tx.prepare(&format!("INSERT INTO \"{TABLE}\" VALUES ({marks})")).map_err(|e| e.to_string())?;
        for r in 0..t.rows {
            let vals: Vec<rusqlite::types::Value> = t
                .columns
                .iter()
                .map(|c| {
                    use rusqlite::types::Value as V;
                    match &c.data {
                        Data::Int(v) => v[r].map_or(V::Null, V::Integer),
                        Data::Float(v) => v[r].map_or(V::Null, V::Real),
                        Data::Text { .. } => c.text(r).map_or(V::Null, |s| V::Text(s.to_string())),
                        Data::Time(v) => {
                            v[r].map_or(V::Null, |x| V::Text(crate::time::to_naive(x).format("%Y-%m-%d %H:%M:%S").to_string()))
                        }
                        Data::Bool(v) => v[r].map_or(V::Null, |b| V::Integer(b as i64)),
                    }
                })
                .collect();
            st.execute(rusqlite::params_from_iter(vals)).map_err(|e| e.to_string())?;
        }
    }
    tx.execute_batch("CREATE TABLE \"設備マスタ\" (\"設備\" TEXT, \"工程\" TEXT, \"能力t_h\" REAL);").map_err(|e| e.to_string())?;
    for (i, (name, step, _)) in LINES.iter().enumerate() {
        tx.execute("INSERT INTO \"設備マスタ\" VALUES (?,?,?)", rusqlite::params![name, step, 8.0 + i as f64 * 1.5])
            .map_err(|e| e.to_string())?;
    }
    // 設備と合金の組ごとの目標（設備だけ・合金だけでは 1 行に決まらない。2 列でつなぐ見本）
    tx.execute_batch("CREATE TABLE \"合金別の目標\" (\"設備\" TEXT, \"合金\" TEXT, \"目標良品率\" REAL);").map_err(|e| e.to_string())?;
    for (i, (name, _, _)) in LINES.iter().enumerate() {
        for (k, alloy) in ALLOYS.iter().enumerate() {
            let goal = 0.86 + ((i * 3 + k * 5) % 9) as f64 * 0.01;
            tx.execute("INSERT INTO \"合金別の目標\" VALUES (?,?,?)", rusqlite::params![name, alloy, goal]).map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())
}

/// 見本を Parquet に書く（日時は時差なしの ms・はい/いいえは Boolean）。
pub fn write_parquet(path: &Path, n: usize, end: i64) -> Result<(), String> {
    use arrow_array::{ArrayRef, BooleanArray, Float64Array, Int64Array, RecordBatch, StringArray, TimestampMillisecondArray};
    use arrow_schema::{DataType, Field, Schema, TimeUnit};
    let t = table(n, end);
    let mut fields = vec![];
    let mut arrays: Vec<ArrayRef> = vec![];
    for c in &t.columns {
        let (dt, a): (DataType, ArrayRef) = match &c.data {
            Data::Int(v) => (DataType::Int64, Arc::new(Int64Array::from(v.clone()))),
            Data::Float(v) => (DataType::Float64, Arc::new(Float64Array::from(v.clone()))),
            Data::Time(v) => (DataType::Timestamp(TimeUnit::Millisecond, None), Arc::new(TimestampMillisecondArray::from(v.clone()))),
            Data::Bool(v) => (DataType::Boolean, Arc::new(BooleanArray::from(v.clone()))),
            Data::Text { .. } => {
                let v: Vec<Option<&str>> = (0..t.rows).map(|r| c.text(r).map(|s| &**s)).collect();
                (DataType::Utf8, Arc::new(StringArray::from(v)))
            }
        };
        fields.push(Field::new(&c.name, dt, true));
        arrays.push(a);
    }
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(schema.clone(), arrays).map_err(|e| e.to_string())?;
    let f = std::fs::File::create(path).map_err(|e| format!("{} を作れません: {e}", path.display()))?;
    let props = parquet::file::properties::WriterProperties::builder().set_compression(parquet::basic::Compression::SNAPPY).build();
    let mut w = parquet::arrow::ArrowWriter::try_new(f, schema, Some(props)).map_err(|e| e.to_string())?;
    w.write(&batch).map_err(|e| e.to_string())?;
    w.close().map_err(|e| e.to_string())?;
    Ok(())
}

/// 見本のファイルを作業の場所に用意する（無ければ作る）。→ SQLite の道
pub fn ensure(dir: &Path) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{} を作れません: {e}", dir.display()))?;
    let p = dir.join("見本_仕上ライン.sqlite3");
    if !p.exists() {
        let end = crate::time::Bucket::Hour.floor(crate::time::now());
        write_sqlite(&p, 6000, end)?;
    }
    Ok(p)
}

/// 見本の終わりの時刻の字（試験の目印）。
pub fn describe(end: i64) -> String {
    format!("{} までの約 120 日", format(end))
}
