//! 排程的下次送出時間與報告期間（只用來顯示，實際執行以伺服器為準）。一律以伺服器時區計算。

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, Zoned};
use whatplus_proto::{ManualRange, ScheduleKind};

const WEEKDAYS_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const WEEKDAYS_ZH: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

/// 伺服器時區的現在時間。時區未知或這台電腦不認得時回傳 `None`，畫面上就不顯示時間。
pub fn server_now(timezone: &str) -> Option<Zoned> {
    let tz = TimeZone::get(timezone).ok()?;
    Some(Timestamp::now().to_zoned(tz))
}

/// `now` 之後第一次送出的時間。
pub fn next_run(kind: ScheduleKind, now: &Zoned) -> Option<Zoned> {
    let today = now.date();
    let first = today.first_of_month();
    let (hour, minute, dates) = match kind {
        ScheduleKind::Daily { hour, minute } => (hour, minute, [today, today.tomorrow().ok()?]),
        ScheduleKind::Weekly {
            weekday,
            hour,
            minute,
        } => {
            let current = i64::from(today.weekday().to_monday_one_offset());
            let ahead = (i64::from(weekday) - current).rem_euclid(7);
            let date = today.checked_add(ahead.days()).ok()?;
            (hour, minute, [date, date.checked_add(7.days()).ok()?])
        }
        ScheduleKind::Monthly { hour, minute } => {
            (hour, minute, [first, first.checked_add(1.month()).ok()?])
        }
    };
    dates.into_iter().find_map(|d| {
        let due = d
            .at(hour as i8, minute as i8, 0, 0)
            .to_zoned(now.time_zone().clone())
            .ok()?;
        (due > *now).then_some(due)
    })
}

/// 手動發送的期間，例如 `2026-12-24`、`2026-12-19 – 2026-12-25`。
pub fn range_label(range: ManualRange, now: &Zoned) -> Option<String> {
    let today = now.date();
    let (start, end): (Date, Date) = match range {
        ManualRange::Today => (today, today),
        ManualRange::Yesterday => (today.yesterday().ok()?, today.yesterday().ok()?),
        ManualRange::Last7Days => (today.checked_sub(6.days()).ok()?, today),
        ManualRange::Last30Days => (today.checked_sub(29.days()).ok()?, today),
        ManualRange::ThisMonth => (today.first_of_month(), today),
        ManualRange::LastMonth => {
            let last = today.first_of_month().yesterday().ok()?;
            (last.first_of_month(), last)
        }
        ManualRange::ThisYear => (today.first_of_year(), today),
        ManualRange::Between { since, until } => (since, until),
    };
    Some(if start == end {
        start.to_string()
    } else {
        format!("{start} – {end}")
    })
}

/// 例如 `12/26（六）09:00`、`Sat 12/26 09:00`。
pub fn short(time: &Zoned, zh: bool) -> String {
    let i = (time.weekday().to_monday_one_offset() - 1) as usize;
    let (month, day, hour, minute) = (time.month(), time.day(), time.hour(), time.minute());
    if zh {
        format!("{month}/{day}（{}）{hour:02}:{minute:02}", WEEKDAYS_ZH[i])
    } else {
        format!("{} {month}/{day} {hour:02}:{minute:02}", WEEKDAYS_EN[i])
    }
}

/// 伺服器記錄的時間（RFC 3339）換成伺服器時區；無法解析時原樣顯示。
pub fn recorded(text: &str, timezone: &str, zh: bool) -> String {
    match (text.parse::<Timestamp>(), TimeZone::get(timezone)) {
        (Ok(t), Ok(tz)) => short(&t.to_zoned(tz), zh),
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Zoned {
        // 週五
        "2026-12-25T09:00:00+08:00[Asia/Taipei]".parse().unwrap()
    }

    fn next(kind: ScheduleKind) -> String {
        short(&next_run(kind, &now()).unwrap(), true)
    }

    #[test]
    fn next_run_is_strictly_after_now() {
        assert_eq!(
            next(ScheduleKind::Daily { hour: 9, minute: 1 }),
            "12/25（五）09:01"
        );
        assert_eq!(
            next(ScheduleKind::Daily { hour: 9, minute: 0 }),
            "12/26（六）09:00"
        );
        let weekly = |weekday, hour| ScheduleKind::Weekly {
            weekday,
            hour,
            minute: 0,
        };
        assert_eq!(next(weekly(5, 10)), "12/25（五）10:00");
        assert_eq!(next(weekly(5, 9)), "1/1（五）09:00");
        assert_eq!(next(weekly(1, 9)), "12/28（一）09:00");
        assert_eq!(
            next(ScheduleKind::Monthly { hour: 0, minute: 0 }),
            "1/1（五）00:00"
        );
    }

    #[test]
    fn range_labels() {
        let label = |r| range_label(r, &now()).unwrap();
        assert_eq!(label(ManualRange::Yesterday), "2026-12-24");
        assert_eq!(label(ManualRange::Last7Days), "2026-12-19 – 2026-12-25");
        assert_eq!(label(ManualRange::LastMonth), "2026-11-01 – 2026-11-30");
        assert_eq!(label(ManualRange::ThisYear), "2026-01-01 – 2026-12-25");
    }

    #[test]
    fn recorded_time_uses_server_zone() {
        let t = recorded("2026-12-25T01:00:00Z", "Asia/Taipei", false);
        assert_eq!(t, "Fri 12/25 09:00");
        assert_eq!(recorded("?", "Asia/Taipei", false), "?");
    }
}
