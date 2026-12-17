//! 数の字（3 桁ごとのカンマ・桁の大きさに合わせた小数・大きい数の「万」「億」）。

/// 数を字にする（表のセル・札。小数は大きさに合わせて 0〜3 桁、末尾の 0 は書かない）。
pub fn number(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let a = v.abs();
    let digits = if a >= 1000.0 || a == a.trunc() {
        0
    } else if a >= 10.0 {
        1
    } else if a >= 1.0 {
        2
    } else {
        3
    };
    grouped(v, digits)
}

/// 小数の桁を決めて、3 桁ごとにカンマを入れる（末尾の 0 は消す）。
pub fn grouped(v: f64, digits: usize) -> String {
    let s = format!("{:.*}", digits, v);
    let (sign, s) = s.strip_prefix('-').map(|r| ("-", r)).unwrap_or(("", s.as_str()));
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let mut out = String::with_capacity(s.len() + 6);
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    let frac = frac.trim_end_matches('0');
    let body = if frac.is_empty() { out } else { format!("{out}.{frac}") };
    if body == "0" {
        body
    } else {
        format!("{sign}{body}")
    }
}

/// 大きな数を短く（「1.2万」「3.4億」。KPI の大きな数字・軸の目盛り）。1 万未満はそのまま。
pub fn compact(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let a = v.abs();
    let (d, unit) = if a >= 1e12 {
        (1e12, "兆")
    } else if a >= 1e8 {
        (1e8, "億")
    } else if a >= 1e4 {
        (1e4, "万")
    } else {
        return number(v);
    };
    let x = v / d;
    let digits = if x.abs() >= 100.0 {
        0
    } else if x.abs() >= 10.0 {
        1
    } else {
        2
    };
    format!("{}{unit}", grouped(x, digits))
}

/// 割合の字（「+12.3%」「−4%」。前の期間と比べる札）。
pub fn percent_change(now: f64, prev: f64) -> Option<String> {
    if !(now.is_finite() && prev.is_finite()) || prev == 0.0 {
        return None;
    }
    let p = (now - prev) / prev.abs() * 100.0;
    let digits = if p.abs() >= 10.0 { 0 } else { 1 };
    let body = grouped(p.abs(), digits);
    Some(if p > 0.0 {
        format!("+{body}%")
    } else if p < 0.0 {
        format!("−{body}%")
    } else {
        "±0%".into()
    })
}

/// 軸の目盛り（0 から上へ、きりのよい刻みで 4〜6 本）。→ (刻み, 上端)
pub fn nice_ticks(max: f64) -> (f64, f64) {
    if !(max.is_finite() && max > 0.0) {
        return (1.0, 1.0);
    }
    let raw = max / 5.0;
    let p = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * p).find(|s| *s >= raw).unwrap_or(10.0 * p);
    (step, (max / step).ceil() * step)
}

/// バイトの大きさ（「12.3 MB」）。
pub fn bytes(n: u64) -> String {
    let n = n as f64;
    if n >= 1e9 {
        format!("{:.1} GB", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1} MB", n / 1e6)
    } else if n >= 1e3 {
        format!("{:.0} KB", n / 1e3)
    } else {
        format!("{n} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_at_a_glance() {
        assert_eq!(number(1234567.0), "1,234,567");
        assert_eq!(number(1234.56), "1,235");
        assert_eq!(number(12.345), "12.3");
        assert_eq!(number(1.5), "1.5");
        assert_eq!(number(0.0125), "0.013");
        assert_eq!(number(-9876.0), "-9,876");
        assert_eq!(number(-0.0001), "0");
        assert_eq!(compact(123456.0), "12.3万");
        assert_eq!(compact(345_000_000.0), "3.45億");
        assert_eq!(compact(950.0), "950");
        assert_eq!(percent_change(112.0, 100.0).as_deref(), Some("+12%"));
        assert_eq!(percent_change(96.0, 100.0).as_deref(), Some("−4%"));
        assert_eq!(percent_change(5.0, 0.0), None);
    }

    #[test]
    fn ticks_are_round() {
        assert_eq!(nice_ticks(87.0), (20.0, 100.0));
        assert_eq!(nice_ticks(1234.0), (250.0, 1250.0));
        assert_eq!(nice_ticks(0.0), (1.0, 1.0));
    }
}
