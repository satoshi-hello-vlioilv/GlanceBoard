//! 列の性質（左の「データ」の欄と、パネルの組み立て・最初のボードの組み方が使う）。

use crate::query::{BLANK, key_text};
use crate::table::{Column, Data, Kind, NULL, Table};
use foldhash::{HashMap, HashMapExt};

/// 列 1 つの性質。
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnStat {
    pub name: String,
    pub kind: Kind,
    pub nulls: usize,
    /// 種類の数（数えるのを途中でやめたら、その時の数で `distinct_capped` が真）
    pub distinct: usize,
    pub distinct_capped: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// 多い値の上位（字と件数。文字・整数・はい/いいえの列）
    pub top: Vec<(String, usize)>,
    /// 項目として分けるのに向く（種類が 2〜60）
    pub categorical: bool,
    /// 番号らしい（名前が ID・番号・No・コード、または値がほぼ全部違う）
    pub identifier: bool,
}

/// 種類を数える上限（これを超えたら数えるのをやめる）。
const DISTINCT_CAP: usize = 50_000;

fn looks_like_id(name: &str) -> bool {
    let n = name.to_lowercase();
    ["id", "番号", "no", "コード", "code", "key", "lot", "ロット", "シリアル", "serial"].iter().any(|k| n.contains(k))
}

pub fn profile(t: &Table) -> Vec<ColumnStat> {
    t.columns
        .iter()
        .map(|c| {
            let kind = c.kind();
            let nulls = (0..t.rows).filter(|&r| c.is_null(r)).count();
            let (mut min, mut max) = (None::<f64>, None::<f64>);
            for r in 0..t.rows {
                if let Some(x) = c.num(r) {
                    min = Some(min.map_or(x, |m| m.min(x)));
                    max = Some(max.map_or(x, |m| m.max(x)));
                }
            }
            let (distinct, capped, top) = match &c.data {
                Data::Text { dict, codes } => {
                    let mut n = vec![0usize; dict.len()];
                    codes.iter().filter(|&&k| k != NULL).for_each(|&k| n[k as usize] += 1);
                    let used = n.iter().filter(|&&x| x > 0).count();
                    let mut top: Vec<(String, usize)> =
                        n.iter().enumerate().filter(|&(_, &x)| x > 0).map(|(i, &x)| (dict[i].to_string(), x)).collect();
                    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                    top.truncate(12);
                    (used, false, top)
                }
                Data::Float(_) | Data::Time(_) => {
                    let mut seen = std::collections::HashSet::new();
                    let mut capped = false;
                    for r in 0..t.rows {
                        if let Some(x) = c.num(r) {
                            seen.insert(x.to_bits());
                            if seen.len() >= DISTINCT_CAP {
                                capped = true;
                                break;
                            }
                        }
                    }
                    (seen.len(), capped, vec![])
                }
                Data::Int(_) | Data::Bool(_) => {
                    let mut m: HashMap<String, usize> = HashMap::new();
                    let mut capped = false;
                    for r in 0..t.rows {
                        if c.is_null(r) {
                            continue;
                        }
                        *m.entry(key_text(c, r)).or_default() += 1;
                        if m.len() >= DISTINCT_CAP {
                            capped = true;
                            break;
                        }
                    }
                    let mut top: Vec<(String, usize)> = m.into_iter().collect();
                    let d = top.len();
                    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                    top.truncate(12);
                    (d, capped, top)
                }
            };
            let filled = t.rows - nulls;
            let identifier =
                looks_like_id(&c.name) || (filled > 50 && distinct * 10 >= filled * 9 && kind != Kind::Time && kind != Kind::Float);
            let categorical = matches!(kind, Kind::Text | Kind::Int | Kind::Bool) && (2..=60).contains(&distinct) && !identifier;
            let top = if nulls > 0 && matches!(kind, Kind::Text | Kind::Int | Kind::Bool) {
                let mut v = top;
                v.push((BLANK.into(), nulls));
                v.sort_by_key(|x| std::cmp::Reverse(x.1));
                v.truncate(12);
                v
            } else {
                top
            };
            ColumnStat { name: c.name.clone(), kind, nulls, distinct, distinct_capped: capped, min, max, top, categorical, identifier }
        })
        .collect()
}

/// 列の値の一覧（多い順・上限つき）。表全体で数える。
pub fn values(t: &Table, column: &str, limit: usize) -> Vec<(String, usize)> {
    let Some(c) = t.col(column) else { return vec![] };
    let mut v = counts(c, None, t.rows);
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(limit);
    v
}

/// 「＋ 絞る」の値の一覧: 値は表全体から選び（上限つき）、件数は rows の中で数える。
/// ボード（期間・ほかの絞り込み）と同じ数え方になり、rows に無い値も 0 件として後ろに残る（期間の外の値も選べる）。
/// 並びは rows の中で多い順、同じなら表全体で多い順。
pub fn values_within(t: &Table, column: &str, rows: &[u32], limit: usize) -> Vec<(String, usize)> {
    let Some(c) = t.col(column) else { return vec![] };
    let inside: HashMap<String, usize> = counts(c, Some(rows), t.rows).into_iter().collect();
    let mut v: Vec<(String, usize, usize)> = values(t, column, limit)
        .into_iter()
        .map(|(k, all)| {
            let n = inside.get(&k).copied().unwrap_or(0);
            (k, n, all)
        })
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)).then_with(|| a.0.cmp(&b.0)));
    v.into_iter().map(|(k, n, _)| (k, n)).collect()
}

/// 値ごとの件数（並びは決めない）。rows が無ければ全部の行。文字の列は辞書の番号で数える（行が多くても速い）。
fn counts(c: &Column, rows: Option<&[u32]>, all: usize) -> Vec<(String, usize)> {
    let each = |f: &mut dyn FnMut(usize)| match rows {
        Some(r) => r.iter().for_each(|&r| f(r as usize)),
        None => (0..all).for_each(f),
    };
    if let Data::Text { dict, codes } = &c.data {
        let mut n = vec![0usize; dict.len() + 1];
        each(&mut |r| {
            let k = codes[r];
            n[if k == NULL { dict.len() } else { k as usize }] += 1;
        });
        n.iter()
            .enumerate()
            .filter(|(_, n)| **n > 0)
            .map(|(i, &n)| (dict.get(i).map_or_else(|| BLANK.to_string(), |d| d.to_string()), n))
            .collect()
    } else {
        let mut m: HashMap<String, usize> = HashMap::new();
        each(&mut |r| *m.entry(key_text(c, r)).or_default() += 1);
        m.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_categories_from_identifiers() {
        let t = crate::sample::table(600, crate::time::parse("2026-10-02 12:00").unwrap());
        let p = profile(&t);
        let get = |n: &str| p.iter().find(|s| s.name == n).unwrap();
        assert!(get("設備").categorical && !get("設備").identifier);
        assert!(get("ロット番号").identifier && !get("ロット番号").categorical);
        assert_eq!(get("開始日時").kind, Kind::Time);
        assert!(get("重量kg").min.unwrap() > 0.0);
        assert!(get("不良区分").top.iter().any(|(k, _)| k == "なし"));
        assert_eq!(values(&t, "直", 10).len(), 3);
        let v = values(&t, "設備", 100);
        assert_eq!(v.iter().map(|(_, n)| n).sum::<usize>(), 600, "全部の行を数える");
        assert!(v.windows(2).all(|w| w[0].1 >= w[1].1), "多い順");
    }

    /// 期間などで絞った行の中で数える。値は表全体から（絞った行に無い値も 0 件で残る）。
    #[test]
    fn counts_values_within_the_rows_but_keeps_every_value() {
        let t = crate::sample::table(600, crate::time::parse("2026-10-02 12:00").unwrap());
        let all = values(&t, "設備", 100);
        let rows: Vec<u32> = (0..100).collect();
        let v = values_within(&t, "設備", &rows, 100);
        assert_eq!(v.len(), all.len(), "どの値も残る");
        assert_eq!(v.iter().map(|(_, n)| n).sum::<usize>(), 100, "渡した行だけを数える");
        assert!(v.windows(2).all(|w| w[0].1 >= w[1].1), "絞った中で多い順");
        let none = values_within(&t, "設備", &[], 100);
        assert!(none.iter().all(|(_, n)| *n == 0) && none.len() == all.len(), "行が無くても値は選べる");
        assert_eq!(
            none.iter().map(|(k, _)| k).collect::<Vec<_>>(),
            all.iter().map(|(k, _)| k).collect::<Vec<_>>(),
            "同じ件数なら表全体の順"
        );
    }
}
