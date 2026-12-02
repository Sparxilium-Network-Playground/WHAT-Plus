//! 分析頁的數字、金額、時間格式化（移植自 WHAT）。

use jiff::{Timestamp, tz::TimeZone};

/// 千分位整數：47879477 → "47,879,477"。
pub fn int(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// 精簡 token 數：1234 → "1.2K"、47879477 → "47.9M"。
pub fn compact(value: f64) -> String {
    let abs = value.abs();
    let (scaled, suffix) = if abs >= 1e9 {
        (value / 1e9, "B")
    } else if abs >= 1e6 {
        (value / 1e6, "M")
    } else if abs >= 1e3 {
        (value / 1e3, "K")
    } else {
        return format!("{}", value.round() as i64);
    };
    if scaled.abs() >= 100.0 {
        format!("{scaled:.0}{suffix}")
    } else {
        format!("{scaled:.1}{suffix}")
    }
}

pub fn tokens(value: u64) -> String {
    compact(value as f64)
}

/// 美元金額：小於 1 分但大於 0 時顯示 "<$0.01"。
pub fn usd(value: f64) -> String {
    if value > 0.0 && value < 0.005 {
        "<$0.01".to_string()
    } else if value >= 10_000.0 {
        format!("${}", int(value.round() as u64))
    } else {
        format!("${value:.2}")
    }
}

/// 表格用金額（固定 2 位小數，方便比較）。
pub fn usd_plain(value: f64) -> String {
    format!("{value:.2}")
}

/// 含星期的日期：中文 "2026-11-07（週六）"、英文 "2026-11-07 (Sat)"。
pub fn date_long(date: jiff::civil::Date, zh: bool) -> String {
    use jiff::civil::Weekday::*;
    if !zh {
        return date.strftime("%Y-%m-%d (%a)").to_string();
    }
    let day = match date.weekday() {
        Monday => "一",
        Tuesday => "二",
        Wednesday => "三",
        Thursday => "四",
        Friday => "五",
        Saturday => "六",
        Sunday => "日",
    };
    format!("{}（週{day}）", date.strftime("%Y-%m-%d"))
}

pub fn local(ts: Timestamp, tz: &TimeZone, pattern: &str) -> String {
    ts.to_zoned(tz.clone()).strftime(pattern).to_string()
}

pub fn date_time(ts: Timestamp, tz: &TimeZone) -> String {
    local(ts, tz, "%Y-%m-%d %H:%M")
}

pub fn time(ts: Timestamp, tz: &TimeZone) -> String {
    local(ts, tz, "%H:%M")
}

pub fn minutes(zh: bool, total_minutes: i64) -> String {
    let total = total_minutes.max(0);
    let (h, m) = (total / 60, total % 60);
    match (h > 0, zh) {
        (true, true) => format!("{h} 小時 {m} 分"),
        (true, false) => format!("{h}h {m}m"),
        (false, true) => format!("{m} 分"),
        (false, false) => format!("{m}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers() {
        assert_eq!(int(0), "0");
        assert_eq!(int(1000), "1,000");
        assert_eq!(int(47_879_477), "47,879,477");
        assert_eq!(compact(950.0), "950");
        assert_eq!(compact(1234.0), "1.2K");
        assert_eq!(compact(132_217_976.0), "132M");
        assert_eq!(usd(0.0), "$0.00");
        assert_eq!(usd(0.001), "<$0.01");
        assert_eq!(usd(12345.6), "$12,346");
    }

    #[test]
    fn formats_minutes_and_dates() {
        assert_eq!(minutes(false, 200), "3h 20m");
        assert_eq!(minutes(true, 45), "45 分");
        assert_eq!(minutes(false, -5), "0m");
        let d = jiff::civil::date(2026, 11, 7);
        assert_eq!(date_long(d, true), "2026-11-07（週六）");
        assert_eq!(date_long(d, false), "2026-11-07 (Sat)");
    }
}
