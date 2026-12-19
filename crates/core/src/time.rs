//! 日時（壁の時計の時刻を 1970-01-01 00:00 からの ms で持つ）: 字から読む・字にする・まとめる単位。

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

pub const SEC: i64 = 1000;
pub const MIN: i64 = 60 * SEC;
pub const HOUR: i64 = 60 * MIN;
pub const DAY: i64 = 24 * HOUR;

/// 読める字の形（区切りのある物だけ。20261002 のような数字だけの字は、ロット番号などと見分けられないので読まない）。
const FORMATS: [&str; 8] = [
    "%Y-%m-%d %H:%M:%S%.f",
    "%Y-%m-%dT%H:%M:%S%.f",
    "%Y/%m/%d %H:%M:%S%.f",
    "%Y-%m-%d %H:%M",
    "%Y/%m/%d %H:%M",
    "%Y-%m-%dT%H:%M",
    "%Y.%m.%d %H:%M:%S",
    "%Y年%m月%d日 %H:%M:%S",
];
const DATE_FORMATS: [&str; 4] = ["%Y-%m-%d", "%Y/%m/%d", "%Y.%m.%d", "%Y年%m月%d日"];

pub fn from_naive(n: NaiveDateTime) -> i64 {
    n.and_utc().timestamp_millis()
}

pub fn to_naive(ms: i64) -> NaiveDateTime {
    DateTime::from_timestamp_millis(ms).map(|d| d.naive_utc()).unwrap_or_default()
}

/// 時差つきの時刻（UTC の ms）を、この PC の壁の時計の時刻にする。
pub fn utc_to_local(ms: i64) -> i64 {
    match DateTime::from_timestamp_millis(ms) {
        Some(d) => from_naive(d.with_timezone(&Local).naive_local()),
        None => ms,
    }
}

/// 字を日時として読む（読めなければ None）。前後の空白は無視し、末尾の Z・時差つきはこの PC の時刻へ直す。
pub fn parse(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 8 || !s.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(utc_to_local(d.timestamp_millis()));
    }
    for f in FORMATS {
        if let Ok(n) = NaiveDateTime::parse_from_str(s, f) {
            return Some(from_naive(n));
        }
    }
    for f in DATE_FORMATS {
        if let Ok(d) = NaiveDate::parse_from_str(s, f) {
            return Some(from_naive(d.and_hms_opt(0, 0, 0)?));
        }
    }
    None
}

/// 時の流れをまとめる単位。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    Hour,
    Shift8,
    Day,
    Week,
    /// 半月（1〜15 日・16 日〜月末）
    HalfMonth,
    Month,
    /// 四半期（1〜3 月・4〜6 月・7〜9 月・10〜12 月）
    Quarter,
    /// 半期（1〜6 月・7〜12 月）
    Half,
    Year,
}

impl Bucket {
    pub const ALL: [Bucket; 9] = [
        Bucket::Hour,
        Bucket::Shift8,
        Bucket::Day,
        Bucket::Week,
        Bucket::HalfMonth,
        Bucket::Month,
        Bucket::Quarter,
        Bucket::Half,
        Bucket::Year,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Bucket::Hour => "時間ごと",
            Bucket::Shift8 => "8時間ごと",
            Bucket::Day => "日ごと",
            Bucket::Week => "週ごと",
            Bucket::HalfMonth => "半月ごと",
            Bucket::Month => "月ごと",
            Bucket::Quarter => "四半期ごと",
            Bucket::Half => "半期ごと",
            Bucket::Year => "年ごと",
        }
    }

    /// 目盛りとしての短い名前（ガントチャートの目盛りの選び）。
    pub fn scale_label(self) -> &'static str {
        match self {
            Bucket::Hour => "時刻",
            Bucket::Shift8 => "8時間",
            Bucket::Day => "日",
            Bucket::Week => "週",
            Bucket::HalfMonth => "半月",
            Bucket::Month => "月",
            Bucket::Quarter => "四半期",
            Bucket::Half => "半期",
            Bucket::Year => "年",
        }
    }

    /// 月でまとめる単位の月の数（半月・日などは None）。
    fn months(self) -> Option<u32> {
        match self {
            Bucket::Month => Some(1),
            Bucket::Quarter => Some(3),
            Bucket::Half => Some(6),
            Bucket::Year => Some(12),
            _ => None,
        }
    }

    /// 範囲の長さから、点が 12〜60 ほどになる単位を選ぶ。
    pub fn auto(span_ms: i64) -> Bucket {
        match span_ms {
            s if s <= 2 * DAY => Bucket::Hour,
            s if s <= 10 * DAY => Bucket::Shift8,
            s if s <= 75 * DAY => Bucket::Day,
            s if s <= 400 * DAY => Bucket::Week,
            s if s <= 5 * 365 * DAY => Bucket::Month,
            _ => Bucket::Year,
        }
    }

    /// 時刻を、その単位の始まりへ切り下げる（週は月曜から）。
    pub fn floor(self, ms: i64) -> i64 {
        let n = to_naive(ms);
        let d = n.date();
        let start = match self {
            Bucket::Hour => d.and_hms_opt(n.hour(), 0, 0),
            Bucket::Shift8 => d.and_hms_opt(n.hour() / 8 * 8, 0, 0),
            Bucket::Day => d.and_hms_opt(0, 0, 0),
            Bucket::Week => (d - Duration::days(d.weekday().num_days_from_monday() as i64)).and_hms_opt(0, 0, 0),
            Bucket::HalfMonth => {
                NaiveDate::from_ymd_opt(d.year(), d.month(), if d.day() < 16 { 1 } else { 16 }).and_then(|x| x.and_hms_opt(0, 0, 0))
            }
            Bucket::Month | Bucket::Quarter | Bucket::Half | Bucket::Year => {
                let k = self.months().unwrap_or(1);
                NaiveDate::from_ymd_opt(d.year(), (d.month() - 1) / k * k + 1, 1).and_then(|x| x.and_hms_opt(0, 0, 0))
            }
        };
        start.map(from_naive).unwrap_or(ms)
    }

    /// 次の区切りの始まり。
    pub fn next(self, start: i64) -> i64 {
        let n = to_naive(start);
        let d = n.date();
        match self {
            Bucket::Hour => start + HOUR,
            Bucket::Shift8 => start + 8 * HOUR,
            Bucket::Day => start + DAY,
            Bucket::Week => start + 7 * DAY,
            Bucket::HalfMonth if d.day() < 16 => start + 15 * DAY,
            Bucket::HalfMonth | Bucket::Month | Bucket::Quarter | Bucket::Half | Bucket::Year => {
                let k = self.months().unwrap_or(1) as i32;
                let m0 = d.year() * 12 + d.month() as i32 - 1 + k;
                NaiveDate::from_ymd_opt(m0.div_euclid(12), m0.rem_euclid(12) as u32 + 1, 1)
                    .and_then(|x| x.and_hms_opt(0, 0, 0))
                    .map(from_naive)
                    .unwrap_or(start + 31 * DAY * k as i64)
            }
        }
    }

    /// 軸に書く字（短く。年が変わる所だけ年を書くのは呼ぶ側）。
    pub fn label_of(self, start: i64) -> String {
        let n = to_naive(start);
        match self {
            Bucket::Hour | Bucket::Shift8 => format!("{}/{} {}時", n.month(), n.day(), n.hour()),
            Bucket::Day => format!("{}/{}({})", n.month(), n.day(), weekday(n.date())),
            Bucket::Week => format!("{}/{}週", n.month(), n.day()),
            Bucket::HalfMonth => format!("{}/{}{}", n.year(), n.month(), if n.day() < 16 { "前半" } else { "後半" }),
            Bucket::Month => format!("{}/{}", n.year(), n.month()),
            Bucket::Quarter => format!("{}/{}〜{}月", n.year(), n.month(), n.month() + 2),
            Bucket::Half => format!("{}/{}〜{}月", n.year(), n.month(), n.month() + 5),
            Bucket::Year => format!("{}年", n.year()),
        }
    }
}

/// 曜日の 1 字。
pub fn weekday(d: NaiveDate) -> &'static str {
    ["月", "火", "水", "木", "金", "土", "日"][d.weekday().num_days_from_monday() as usize]
}

/// 日時の字（表のセル・札）。秒が 0 なら秒を書かない。
pub fn format(ms: i64) -> String {
    let n = to_naive(ms);
    if n.second() == 0 && n.nanosecond() == 0 {
        if n.hour() == 0 && n.minute() == 0 { n.format("%Y/%m/%d").to_string() } else { n.format("%Y/%m/%d %H:%M").to_string() }
    } else {
        n.format("%Y/%m/%d %H:%M:%S").to_string()
    }
}

/// 日付の範囲の字（「2026/08/20〜12/18」。年が同じなら後ろの年を省く。違えば両方に年）。z は範囲に含む最後の時刻。
/// 左の欄のような狭い所でも終わりの日まで読める（「2026/08/20〜2026/1…」と切れない）。
pub fn date_span(a: i64, z: i64) -> String {
    let (a, z) = (to_naive(a), to_naive(z));
    let tail = if a.year() == z.year() { z.format("%m/%d") } else { z.format("%Y/%m/%d") };
    format!("{}〜{}", a.format("%Y/%m/%d"), tail)
}

/// 短い日時の字（「10/2 14:05」。今年でなければ年も）。
pub fn short(ms: i64, now: i64) -> String {
    let n = to_naive(ms);
    if n.year() == to_naive(now).year() {
        format!("{}/{} {:02}:{:02}", n.month(), n.day(), n.hour(), n.minute())
    } else {
        format!("{}/{}/{} {:02}:{:02}", n.year(), n.month(), n.day(), n.hour(), n.minute())
    }
}

/// 今（この PC の壁の時計）。
pub fn now() -> i64 {
    from_naive(Local::now().naive_local())
}

/// 長さを人の言葉に（「3 日」「5 時間」「12 分」）。
pub fn span_words(ms: i64) -> String {
    let ms = ms.max(0);
    if ms >= 2 * DAY {
        format!("{} 日", ms / DAY)
    } else if ms >= 2 * HOUR {
        format!("{} 時間", ms / HOUR)
    } else {
        format!("{} 分", (ms / MIN).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> i64 {
        parse(s).unwrap()
    }

    #[test]
    fn reads_the_usual_shapes() {
        assert_eq!(at("2026-10-02 08:15:30"), at("2026/10/02 08:15:30"));
        assert_eq!(at("2026-10-02T08:15"), at("2026/10/02 08:15"));
        assert_eq!(at("2026-10-02"), at("2026年10月02日"));
        assert!(parse("20261002").is_none(), "数字だけの字はロット番号と見分けられない");
        assert!(parse("CR1").is_none());
        assert!(parse("2026-13-40").is_none());
    }

    #[test]
    fn floors_and_steps_each_bucket() {
        let t = at("2026-10-07 14:35:00"); // 水曜
        assert_eq!(Bucket::Hour.floor(t), at("2026-10-07 14:00"));
        assert_eq!(Bucket::Shift8.floor(t), at("2026-10-07 08:00"));
        assert_eq!(Bucket::Day.floor(t), at("2026-10-07"));
        assert_eq!(Bucket::Week.floor(t), at("2026-10-05"), "週は月曜から");
        assert_eq!(Bucket::Month.floor(t), at("2026-10-01"));
        assert_eq!(Bucket::Year.floor(t), at("2026-01-01"));
        assert_eq!(Bucket::Month.next(at("2026-12-01")), at("2027-01-01"));
        assert_eq!(Bucket::Day.label_of(at("2026-10-07")), "10/7(水)");
        // 半月・四半期・半期
        assert_eq!(Bucket::HalfMonth.floor(t), at("2026-10-01"));
        assert_eq!(Bucket::HalfMonth.floor(at("2026-10-20 09:00")), at("2026-10-16"));
        assert_eq!(Bucket::HalfMonth.next(at("2026-10-01")), at("2026-10-16"));
        assert_eq!(Bucket::HalfMonth.next(at("2026-12-16")), at("2027-01-01"));
        assert_eq!(Bucket::Quarter.floor(t), at("2026-10-01"));
        assert_eq!(Bucket::Quarter.floor(at("2026-05-20")), at("2026-04-01"));
        assert_eq!(Bucket::Quarter.next(at("2026-10-01")), at("2027-01-01"));
        assert_eq!(Bucket::Half.floor(at("2026-05-20")), at("2026-01-01"));
        assert_eq!(Bucket::Half.next(at("2026-07-01")), at("2027-01-01"));
        assert_eq!(Bucket::Year.next(at("2026-01-01")), at("2027-01-01"));
        assert_eq!(Bucket::Quarter.label_of(at("2026-04-01")), "2026/4〜6月");
        assert_eq!(Bucket::HalfMonth.label_of(at("2026-10-16")), "2026/10後半");
        // どの単位も、切り下げた所から次へ進むと先へ進み、次の始まりは切り下げても変わらない
        for b in Bucket::ALL {
            let f = b.floor(t);
            assert!(f <= t && b.next(f) > t, "{b:?}");
            assert_eq!(b.floor(b.next(f)), b.next(f), "{b:?}");
        }
    }

    #[test]
    fn picks_a_bucket_that_gives_a_readable_number_of_points() {
        assert_eq!(Bucket::auto(DAY), Bucket::Hour);
        assert_eq!(Bucket::auto(30 * DAY), Bucket::Day);
        assert_eq!(Bucket::auto(200 * DAY), Bucket::Week);
        assert_eq!(Bucket::auto(3 * 365 * DAY), Bucket::Month);
    }

    #[test]
    fn writes_time_without_needless_zeros() {
        assert_eq!(format(at("2026-10-02")), "2026/10/02");
        assert_eq!(format(at("2026-10-02 08:15")), "2026/10/02 08:15");
        assert_eq!(format(at("2026-10-02 08:15:09")), "2026/10/02 08:15:09");
        assert_eq!(span_words(3 * DAY + HOUR), "3 日");
        assert_eq!(date_span(at("2026-08-20 06:00"), at("2026-12-18 14:59")), "2026/08/20〜12/18");
        assert_eq!(date_span(at("2025-12-20"), at("2026-01-05")), "2025/12/20〜2026/01/05");
    }
}
