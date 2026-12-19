//! ガントチャート: 1 行を「開始〜終了」の棒にして、行の列（設備など）ごとに時の上へ並べる。
//!
//! 決め（docs/DESIGN.md 12 章「ガントチャート」）:
//! - 列は 3 つで足りる: 開始・終了（日時の列）と、行（棒を並べる列。無ければ 1 行）。色分け・棒に書く字は足せば出る。
//! - 終了が空の行は、まだ続いている物として表の最新の時刻まで描く（開いた端で見せる）。終了が開始より前の行は描かず、数を知らせる。
//! - 1 つの行の中で重なる棒は段を分けて並べる（重ねて隠さない）。段は `LEVELS_MAX` まで。
//! - 行が多いときは棒の多い順に上位だけ。並びは名前の順（いつも同じ所にあると探さずに済む）。
//! - 目盛り（時刻〜年）は `Bucket`。選ばなければ見る範囲の長さから決める。

use crate::query::{BLANK, Key, key_text};
use crate::table::{Kind, Table};
use crate::time::{Bucket, DAY, HOUR};
use foldhash::{HashMap, HashMapExt};

/// 1 つの行の中で、重なる棒を分ける段の上限（これを超えると、いちばん早く空く段に重ねる）。
pub const LEVELS_MAX: u16 = 6;
/// 描く棒の上限（これより多いと、見る範囲の早い物から）。
pub const BARS_MAX: usize = 3000;

/// 棒 1 本。
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub from: i64,
    pub to: i64,
    /// 終了が空（まだ続いている。to は表の最新の時刻）
    pub open: bool,
    /// 行の中の段（0 から）
    pub level: u16,
    /// 色分けの項目の番号（keys の中。色分けが無ければ 0）
    pub color: u8,
    /// 棒に書く字
    pub label: Option<String>,
}

/// 行 1 つ（設備など）。
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub key: Key,
    pub bars: Vec<Bar>,
    /// 段の数（1 以上）
    pub levels: u16,
}

/// ガントチャートの答え。
#[derive(Clone, Debug, PartialEq)]
pub struct Gantt {
    pub lanes: Vec<Lane>,
    /// 色分けの項目（多い順。上位に入らなかった物は最後の Key::Rest）。色分けが無ければ空
    pub keys: Vec<Key>,
    /// 見る範囲（ms。終わりは含まない）
    pub span: (i64, i64),
    /// 目盛り
    pub bucket: Bucket,
    /// 範囲に入った棒の数・描いた数（上限で切ったら少ない）
    pub items: usize,
    pub drawn: usize,
    /// まだ続いている（終了が空の）棒の数
    pub open: usize,
    /// 終了が開始より前で描かなかった行の数
    pub bad: usize,
    /// 上位に入らず省いた行（設備など）の数
    pub rest_lanes: usize,
    /// 表の最新の時刻（「今ここまで」の線）
    pub latest: Option<i64>,
}

/// 組み方。
pub struct Spec<'a> {
    pub start: &'a str,
    pub end: &'a str,
    pub lane: Option<&'a str>,
    /// 色分けの列と色の数
    pub split: Option<(&'a str, usize)>,
    pub label: Option<&'a str>,
    /// 行の数の上限
    pub top: usize,
    /// 見る範囲（ボードの期間）。無ければ棒のある所全部
    pub window: Option<(i64, i64)>,
    /// 表の最新の時刻（終了が空の棒の終わり）
    pub latest: Option<i64>,
    pub bucket: Option<Bucket>,
}

/// 行（rows）から棒を作り、行の列ごとに並べる。
pub fn gantt(t: &Table, rows: &[u32], s: &Spec) -> Result<Gantt, String> {
    if s.start == s.end {
        return Err("開始と終了に、別の日時の列を選んでください（同じ列だと棒の長さが 0 になります）".into());
    }
    let time = |name: &str, role: &str| -> Result<_, String> {
        let c = t.need(name)?;
        if c.kind() != Kind::Time {
            return Err(format!("列「{name}」は日時の列ではありません（{role}は日時の列）"));
        }
        Ok(c)
    };
    let (cs, ce) = (time(s.start, "開始")?, time(s.end, "終了")?);
    let lane_col = s.lane.map(|n| t.need(n)).transpose()?;
    let split_col = s.split.map(|(n, _)| t.need(n)).transpose()?;
    let label_col = s.label.map(|n| t.need(n)).transpose()?;

    // 棒にできる行（開始がある・終了が開始より前でない）
    let mut bad = 0;
    let mut raw: Vec<(u32, i64, i64, bool)> = Vec::with_capacity(rows.len());
    for &r in rows {
        let Some(from) = cs.time(r as usize) else { continue };
        let (to, open) = match ce.time(r as usize) {
            Some(to) => (to, false),
            None => (s.latest.unwrap_or(from).max(from), true),
        };
        if to < from {
            bad += 1;
            continue;
        }
        raw.push((r, from, to, open));
    }
    // 見る範囲（期間が無ければ棒のある所全部）。範囲に掛かる棒だけ
    let span = s.window.unwrap_or_else(|| {
        let lo = raw.iter().map(|b| b.1).min().unwrap_or(0);
        let hi = raw.iter().map(|b| b.2).max().unwrap_or(lo);
        (lo, hi.max(lo + 1))
    });
    raw.retain(|b| b.1 < span.1 && b.2 >= span.0);
    let items = raw.len();
    let open = raw.iter().filter(|b| b.3).count();

    // 行の列ごとに分け、棒の多い順に上位だけ（並びは名前の順）
    let lane_of = |r: u32| lane_col.map_or_else(|| "すべて".to_string(), |c| key_text(c, r as usize));
    let mut count: HashMap<String, usize> = HashMap::new();
    for b in &raw {
        *count.entry(lane_of(b.0)).or_default() += 1;
    }
    let mut names: Vec<(String, usize)> = count.into_iter().collect();
    names.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let rest_lanes = names.len().saturating_sub(s.top.max(1));
    names.truncate(s.top.max(1));
    names.sort_by(|a, b| natural(&a.0, &b.0));
    let index: HashMap<String, usize> = names.iter().enumerate().map(|(i, (n, _))| (n.clone(), i)).collect();

    // 色分け（範囲に入った棒で多い順）
    let keys = match (split_col, s.split) {
        (Some(c), Some((_, n))) => {
            let mut m: HashMap<String, usize> = HashMap::new();
            for b in &raw {
                *m.entry(key_text(c, b.0 as usize)).or_default() += 1;
            }
            let mut v: Vec<(String, usize)> = m.into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let rest = v.len().saturating_sub(n);
            let mut keys: Vec<Key> = v.into_iter().take(n).map(|(k, _)| Key::Text(k.into())).collect();
            if rest > 0 {
                keys.push(Key::Rest(rest));
            }
            keys
        }
        _ => vec![],
    };
    let color_of = |r: u32| -> u8 {
        let Some(c) = split_col else { return 0 };
        let k = key_text(c, r as usize);
        keys.iter().position(|x| matches!(x, Key::Text(t) if **t == *k)).unwrap_or(keys.len().saturating_sub(1)) as u8
    };

    // 早い物から、上限まで
    raw.sort_by_key(|b| (b.1, b.2));
    let mut lanes: Vec<Lane> = names.iter().map(|(n, _)| Lane { key: Key::Text(n.as_str().into()), bars: vec![], levels: 1 }).collect();
    let mut ends: Vec<Vec<i64>> = vec![vec![]; lanes.len()];
    let mut drawn = 0;
    for &(r, from, to, open) in &raw {
        let Some(&li) = index.get(&lane_of(r)) else { continue };
        if drawn >= BARS_MAX {
            break;
        }
        let level = place(&mut ends[li], from, to);
        let label = label_col.map(|c| key_text(c, r as usize)).filter(|l| l != BLANK);
        lanes[li].bars.push(Bar { from, to, open, level, color: color_of(r), label });
        drawn += 1;
    }
    for (l, e) in lanes.iter_mut().zip(&ends) {
        l.levels = (e.len() as u16).max(1);
    }
    let bucket = s.bucket.unwrap_or_else(|| auto_bucket(span, &raw));
    Ok(Gantt { lanes, keys, span, bucket, items, drawn, open, bad, rest_lanes, latest: s.latest })
}

/// 目盛りを選んでいないときの目盛り: 期間の長さから決める目盛りと、棒の長さ（真ん中の値）から決める目盛りの、細かい方。
/// 30 日に 1 時間ほどの棒が並ぶ表を日の目盛りで描くと、棒が点になって読めない。細かい目盛りなら、入らない分は
/// 左右へ送る窓になる（最新の側から見せる）。
pub fn auto_bucket(span: (i64, i64), bars: &[(u32, i64, i64, bool)]) -> Bucket {
    let by_span = Bucket::auto(span.1 - span.0);
    let mut lens: Vec<i64> = bars.iter().map(|b| (b.2 - b.1).max(0)).collect();
    if lens.is_empty() {
        return by_span;
    }
    let mid = lens.len() / 2;
    let median = *lens.select_nth_unstable(mid).1;
    let by_bars = match median {
        m if m <= 3 * HOUR => Bucket::Hour,
        m if m <= 12 * HOUR => Bucket::Shift8,
        m if m <= 3 * DAY => Bucket::Day,
        _ => return by_span,
    };
    by_bars.min(by_span)
}

/// 重ならない段のうち、いちばん上へ置く（段の終わりの時刻を ends に持つ）。段が上限なら、いちばん早く空く段に重ねる。
fn place(ends: &mut Vec<i64>, from: i64, to: i64) -> u16 {
    let at = match ends.iter().position(|&e| e <= from) {
        Some(i) => i,
        None if ends.len() < LEVELS_MAX as usize => {
            ends.push(i64::MIN);
            ends.len() - 1
        }
        None => ends.iter().enumerate().min_by_key(|(_, e)| **e).map_or(0, |(i, _)| i),
    };
    ends[at] = ends[at].max(to);
    at as u16
}

/// 字の中の数を数として比べる（「CR2」が「CR10」より前）。
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| -> Vec<(bool, String)> {
        let mut v: Vec<(bool, String)> = vec![];
        for ch in s.chars() {
            let d = ch.is_ascii_digit();
            match v.last_mut() {
                Some((k, t)) if *k == d => t.push(ch),
                _ => v.push((d, ch.to_string())),
            }
        }
        v
    };
    let (x, y) = (split(a), split(b));
    for ((dx, sx), (dy, sy)) in x.iter().zip(&y) {
        let o = match (dx, dy) {
            (true, true) => sx.parse::<u64>().unwrap_or(0).cmp(&sy.parse::<u64>().unwrap_or(0)),
            _ => sx.cmp(sy),
        };
        if o.is_ne() {
            return o;
        }
    }
    x.len().cmp(&y.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::{Column, Data, Table, TextBuilder};
    use crate::time::{DAY, HOUR, parse};

    fn table(rows: &[(&str, &str, Option<&str>)]) -> Table {
        let at = |s: &str| parse(s).unwrap();
        let mut lane = TextBuilder::with_capacity(rows.len());
        let mut lot = TextBuilder::with_capacity(rows.len());
        for (i, r) in rows.iter().enumerate() {
            lane.push(Some(r.0));
            lot.push(Some(&format!("L{i}")));
        }
        Table::new(
            "t",
            vec![
                Column::new("設備", lane.finish()),
                Column::new("開始", Data::Time(rows.iter().map(|r| Some(at(r.1))).collect())),
                Column::new("終了", Data::Time(rows.iter().map(|r| r.2.map(at)).collect())),
                Column::new("ロット", lot.finish()),
            ],
        )
    }

    fn spec<'a>() -> Spec<'a> {
        Spec {
            start: "開始",
            end: "終了",
            lane: Some("設備"),
            split: None,
            label: Some("ロット"),
            top: 10,
            window: None,
            latest: Some(parse("2026-10-03 00:00").unwrap()),
            bucket: None,
        }
    }

    #[test]
    fn bars_go_to_their_lane_and_overlaps_take_another_level() {
        let t = table(&[
            ("CR10", "2026-10-01 08:00", Some("2026-10-01 12:00")),
            ("CR2", "2026-10-01 08:00", Some("2026-10-01 10:00")),
            ("CR2", "2026-10-01 09:00", Some("2026-10-01 11:00")), // 前と重なる → 2 段目
            ("CR2", "2026-10-01 10:00", Some("2026-10-01 13:00")), // 1 段目が空いた
            ("CR2", "2026-10-02 08:00", None),                     // まだ続いている
            ("CR2", "2026-10-02 09:00", Some("2026-10-02 08:00")), // 終了が開始より前
        ]);
        let rows: Vec<u32> = (0..t.rows as u32).collect();
        let g = gantt(&t, &rows, &spec()).unwrap();
        assert_eq!(g.lanes.iter().map(|l| l.key.text(None)).collect::<Vec<_>>(), vec!["CR2", "CR10"], "名前の数の順");
        let cr2 = &g.lanes[0];
        assert_eq!(cr2.bars.iter().map(|b| b.level).collect::<Vec<_>>(), vec![0, 1, 0, 0]);
        assert_eq!(cr2.levels, 2);
        assert!(cr2.bars[3].open && cr2.bars[3].to == parse("2026-10-03 00:00").unwrap(), "終了が空なら最新の時刻まで");
        assert_eq!((g.items, g.drawn, g.open, g.bad), (5, 5, 1, 1));
        assert_eq!(cr2.bars[0].label.as_deref(), Some("L1"));
        // 目盛りを選んでいなければ、期間の長さと棒の長さから決まる細かい方
        assert!(g.bucket <= Bucket::auto(g.span.1 - g.span.0));
    }

    #[test]
    fn the_window_cuts_bars_outside_and_top_keeps_the_busiest_lanes() {
        let t = table(&[
            ("A", "2026-10-01 08:00", Some("2026-10-01 09:00")),
            ("B", "2026-10-01 08:00", Some("2026-10-01 09:00")),
            ("B", "2026-10-01 10:00", Some("2026-10-01 11:00")),
            ("C", "2026-09-01 10:00", Some("2026-09-01 11:00")), // 範囲の外
        ]);
        let rows: Vec<u32> = (0..t.rows as u32).collect();
        let win = (parse("2026-10-01").unwrap(), parse("2026-10-01").unwrap() + DAY);
        let g = gantt(&t, &rows, &Spec { window: Some(win), top: 1, bucket: Some(Bucket::Hour), ..spec() }).unwrap();
        assert_eq!(g.lanes.len(), 1);
        assert_eq!(g.lanes[0].key.text(None), "B");
        assert_eq!(g.rest_lanes, 1, "A は省いた（C は範囲の外なので数えない）");
        assert_eq!((g.span, g.bucket), (win, Bucket::Hour));
        assert!(g.lanes[0].bars.iter().all(|b| b.to - b.from == HOUR));
    }

    #[test]
    fn wrong_columns_say_how_to_fix() {
        let t = table(&[("A", "2026-10-01 08:00", None)]);
        let e = gantt(&t, &[0], &Spec { end: "開始", ..spec() }).unwrap_err();
        assert!(e.contains("別の日時の列"), "{e}");
        let e = gantt(&t, &[0], &Spec { start: "設備", ..spec() }).unwrap_err();
        assert!(e.contains("日時の列ではありません"), "{e}");
    }

    #[test]
    fn many_overlaps_stop_at_the_level_limit() {
        let mut ends = vec![];
        let lv: Vec<u16> = (0..10).map(|_| place(&mut ends, 0, 10)).collect();
        assert_eq!(ends.len(), LEVELS_MAX as usize);
        assert!(lv.iter().all(|&l| l < LEVELS_MAX));
        assert_eq!(natural("CR2", "CR10"), std::cmp::Ordering::Less);
        assert_eq!(natural("A", "A1"), std::cmp::Ordering::Less);
    }
}
