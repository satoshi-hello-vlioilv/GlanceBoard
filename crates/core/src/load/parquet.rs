//! Parquet を読む（Arrow の列の塊を、表の列へ足していく）。

use super::TableInfo;
use crate::table::{Column, Data, Table, TextBuilder};
use crate::time::utc_to_local;
use arrow_array::cast::AsArray;
use arrow_array::types::*;
use arrow_array::{Array, ArrayRef};
use arrow_schema::{DataType, TimeUnit};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use std::fs::File;
use std::path::Path;

/// 1 度に読む行の数（大きいほど速いが、そのぶんメモリを使う）。
const BATCH: usize = 64 * 1024;

fn open(path: &Path) -> Result<ParquetRecordBatchReaderBuilder<File>, String> {
    let f = File::open(path).map_err(|e| format!("{} を開けません: {e}", path.display()))?;
    ParquetRecordBatchReaderBuilder::try_new(f).map_err(|e| format!("{} を Parquet として読めません: {e}", path.display()))
}

pub fn inspect(path: &Path) -> Result<TableInfo, String> {
    let b = open(path)?;
    let rows = b.metadata().file_metadata().num_rows().max(0) as u64;
    let columns = b.schema().fields().iter().map(|f| (f.name().clone(), f.data_type().to_string())).collect();
    Ok(TableInfo { name: super::stem(path), rows: Some(rows), columns })
}

/// 列を作る係（Arrow の型ごと）。
enum Builder {
    Int(Vec<Option<i64>>),
    Float(Vec<Option<f64>>),
    Text(TextBuilder),
    Time(Vec<Option<i64>>),
    Bool(Vec<Option<bool>>),
    /// 読めない型（値なしで埋め、利用者に知らせる）
    Skip(usize),
}

fn is_text(dt: &DataType) -> bool {
    matches!(dt, DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View)
}

fn builder_for(dt: &DataType, n: usize) -> Builder {
    use DataType::*;
    match dt {
        Int8 | Int16 | Int32 | Int64 | UInt8 | UInt16 | UInt32 | UInt64 => Builder::Int(Vec::with_capacity(n)),
        Float32 | Float64 | Decimal128(..) => Builder::Float(Vec::with_capacity(n)),
        Utf8 | LargeUtf8 | Utf8View => Builder::Text(TextBuilder::with_capacity(n)),
        Dictionary(_, v) if is_text(v) => Builder::Text(TextBuilder::with_capacity(n)),
        Timestamp(..) | Date32 | Date64 => Builder::Time(Vec::with_capacity(n)),
        Boolean => Builder::Bool(Vec::with_capacity(n)),
        _ => Builder::Skip(0),
    }
}

/// 列の型の値を、決まった形で足す（値なしは None）。
fn push_prim<T: ArrowPrimitiveType, U>(a: &ArrayRef, out: &mut Vec<Option<U>>, f: impl Fn(T::Native) -> U) {
    let p = a.as_primitive::<T>();
    out.extend((0..p.len()).map(|i| if p.is_null(i) { None } else { Some(f(p.value(i))) }));
}

fn push_text(a: &dyn Array, out: &mut TextBuilder) {
    match a.data_type() {
        DataType::Utf8 => {
            let s = a.as_string::<i32>();
            (0..s.len()).for_each(|i| out.push((!s.is_null(i)).then(|| s.value(i))));
        }
        DataType::LargeUtf8 => {
            let s = a.as_string::<i64>();
            (0..s.len()).for_each(|i| out.push((!s.is_null(i)).then(|| s.value(i))));
        }
        DataType::Utf8View => {
            let s = a.as_string_view();
            (0..s.len()).for_each(|i| out.push((!s.is_null(i)).then(|| s.value(i))));
        }
        _ => {
            // 辞書の形（キー → 字の一覧）
            if let Some(d) = a.as_any_dictionary_opt() {
                let mut vals = TextBuilder::default();
                push_text(d.values().as_ref(), &mut vals);
                let Data::Text { dict, codes } = vals.finish() else { unreachable!() };
                let keys = d.normalized_keys();
                for (i, k) in keys.into_iter().enumerate() {
                    let s = if a.is_null(i) { None } else { codes.get(k).and_then(|&c| dict.get(c as usize)).map(|s| &**s) };
                    out.push(s);
                }
            } else {
                (0..a.len()).for_each(|_| out.push(None));
            }
        }
    }
}

fn append(b: &mut Builder, a: &ArrayRef) {
    use DataType as D;
    match b {
        Builder::Int(v) => match a.data_type() {
            D::Int8 => push_prim::<Int8Type, _>(a, v, i64::from),
            D::Int16 => push_prim::<Int16Type, _>(a, v, i64::from),
            D::Int32 => push_prim::<Int32Type, _>(a, v, i64::from),
            D::Int64 => push_prim::<Int64Type, _>(a, v, |x| x),
            D::UInt8 => push_prim::<UInt8Type, _>(a, v, i64::from),
            D::UInt16 => push_prim::<UInt16Type, _>(a, v, i64::from),
            D::UInt32 => push_prim::<UInt32Type, _>(a, v, i64::from),
            D::UInt64 => push_prim::<UInt64Type, _>(a, v, |x| i64::try_from(x).unwrap_or(i64::MAX)),
            _ => v.extend(std::iter::repeat_n(None, a.len())),
        },
        Builder::Float(v) => match a.data_type() {
            D::Float32 => push_prim::<Float32Type, _>(a, v, f64::from),
            D::Float64 => push_prim::<Float64Type, _>(a, v, |x| x),
            D::Decimal128(_, s) => {
                let k = 10f64.powi(*s as i32);
                push_prim::<Decimal128Type, _>(a, v, |x| x as f64 / k)
            }
            _ => v.extend(std::iter::repeat_n(None, a.len())),
        },
        Builder::Text(t) => push_text(a.as_ref(), t),
        Builder::Time(v) => match a.data_type() {
            D::Timestamp(unit, tz) => {
                let utc = tz.is_some();
                let fix = move |ms: i64| if utc { utc_to_local(ms) } else { ms };
                match unit {
                    TimeUnit::Second => push_prim::<TimestampSecondType, _>(a, v, |x| fix(x * 1000)),
                    TimeUnit::Millisecond => push_prim::<TimestampMillisecondType, _>(a, v, fix),
                    TimeUnit::Microsecond => push_prim::<TimestampMicrosecondType, _>(a, v, |x| fix(x.div_euclid(1000))),
                    TimeUnit::Nanosecond => push_prim::<TimestampNanosecondType, _>(a, v, |x| fix(x.div_euclid(1_000_000))),
                }
            }
            D::Date32 => push_prim::<Date32Type, _>(a, v, |d| i64::from(d) * crate::time::DAY),
            D::Date64 => push_prim::<Date64Type, _>(a, v, |x| x),
            _ => v.extend(std::iter::repeat_n(None, a.len())),
        },
        Builder::Bool(v) => {
            let p = a.as_boolean();
            v.extend((0..p.len()).map(|i| if p.is_null(i) { None } else { Some(p.value(i)) }));
        }
        Builder::Skip(n) => *n += a.len(),
    }
}

fn finish(b: Builder) -> Data {
    match b {
        Builder::Int(v) => Data::Int(v),
        Builder::Float(v) => Data::Float(v),
        Builder::Text(t) => t.finish(),
        Builder::Time(v) => Data::Time(v),
        Builder::Bool(v) => Data::Bool(v),
        Builder::Skip(n) => Data::Int(vec![None; n]),
    }
}

pub fn load(path: &Path) -> Result<Table, String> {
    let b = open(path)?;
    let n = b.metadata().file_metadata().num_rows().max(0) as usize;
    let schema = b.schema().clone();
    let mut builders: Vec<Builder> = schema.fields().iter().map(|f| builder_for(f.data_type(), n)).collect();
    let reader = b.with_batch_size(BATCH).build().map_err(|e| format!("{} を読めません: {e}", path.display()))?;
    for batch in reader {
        let batch = batch.map_err(|e| format!("{} の途中が読めません: {e}", path.display()))?;
        for (i, b) in builders.iter_mut().enumerate() {
            append(b, batch.column(i));
        }
    }
    let mut notes = vec![];
    let columns = schema
        .fields()
        .iter()
        .zip(builders)
        .map(|(f, b)| {
            if matches!(b, Builder::Skip(_)) {
                notes.push(format!("列「{}」は型 {} を読めないので、空の列にしました", f.name(), f.data_type()));
            }
            Column::new(f.name().clone(), finish(b))
        })
        .collect();
    let mut t = Table::new(super::stem(path), columns);
    t.notes = notes;
    Ok(t)
}
