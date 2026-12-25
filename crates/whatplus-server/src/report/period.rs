//! 報告期間與排程時間的計算（以伺服器時區解讀）。

use anyhow::Result;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{ToSpan, Zoned};
use whatplus_proto::{ManualRange, ScheduleKind};

/// 報告種類（決定標題）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    Daily,
    Weekly,
    Monthly,
    Manual,
}

/// 往前推一期的單位（與上一期比較用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Days(i64),
    Month,
    Year,
}

/// `[start, end)`。
#[derive(Debug, Clone, PartialEq)]
pub struct Period {
    pub kind: ReportKind,
    pub start: Zoned,
    pub end: Zoned,
    pub step: Step,
}

impl Period {
    /// 給人看的期間，例如 `2026-11-12`、`2026-11-06 – 2026-11-12`、`2026-10`。
    pub fn label(&self) -> String {
        let first = self.start.date();
        // `end` 不含在內：剛好是午夜時最後一天是前一天，否則就是當天。
        let last = self
            .end
            .checked_sub(1.nanosecond())
            .map_or(first, |t| t.date())
            .max(first);
        if first == last {
            return first.to_string();
        }
        if first.day() == 1
            && last.tomorrow().is_ok_and(|d| d.day() == 1)
            && first.month() == last.month()
        {
            return format!("{:04}-{:02}", first.year(), first.month());
        }
        format!("{first} – {last}")
    }

    /// 期間還沒結束（例如「今天」「本月」）。
    pub fn is_partial(&self, now: &Zoned) -> bool {
        self.end > *now
    }

    /// 上一期。期間還沒結束時，上一期也只取到同一個時間點（例如今天到現在 vs 昨天同一時間為止）。
    pub fn previous(&self, now: &Zoned) -> Result<Period> {
        let start = match self.step {
            Step::Days(n) => self.start.checked_sub(n.days())?,
            Step::Month => self.start.checked_sub(1.month())?,
            Step::Year => self.start.checked_sub(1.year())?,
        };
        let end = if self.is_partial(now) {
            let elapsed = self
                .start
                .duration_until(now)
                .max(jiff::SignedDuration::ZERO);
            start.checked_add(elapsed)?.min(self.start.clone())
        } else {
            self.start.clone()
        };
        Ok(Period {
            kind: self.kind,
            start,
            end,
            step: self.step,
        })
    }
}

fn day_start(date: Date, tz: &TimeZone) -> Result<Zoned> {
    Ok(date.to_zoned(tz.clone())?)
}

fn first_of_month(date: Date) -> Date {
    date.first_of_month()
}

pub fn manual_period(range: ManualRange, now: &Zoned) -> Result<Period> {
    let tz = now.time_zone();
    let today = now.date();
    let tomorrow = today.tomorrow()?;
    let (start, end, step) = match range {
        ManualRange::Today => (today, tomorrow, Step::Days(1)),
        ManualRange::Yesterday => (today.yesterday()?, today, Step::Days(1)),
        ManualRange::Last7Days => (today.checked_sub(6.days())?, tomorrow, Step::Days(7)),
        ManualRange::Last30Days => (today.checked_sub(29.days())?, tomorrow, Step::Days(30)),
        ManualRange::ThisMonth => (first_of_month(today), tomorrow, Step::Month),
        ManualRange::LastMonth => {
            let this = first_of_month(today);
            (first_of_month(this.yesterday()?), this, Step::Month)
        }
        ManualRange::ThisYear => (today.first_of_year(), tomorrow, Step::Year),
        // 上一期是前面同樣長度的一段。
        ManualRange::Between { since, until } => {
            let days = since.duration_until(until).as_hours() / 24 + 1;
            (since, until.tomorrow()?, Step::Days(days))
        }
    };
    Ok(Period {
        kind: ReportKind::Manual,
        start: day_start(start, tz)?,
        end: day_start(end, tz)?,
        step,
    })
}

/// 排程在 `due` 觸發時要報告的期間。
pub fn scheduled_period(kind: ScheduleKind, due: &Zoned) -> Result<Period> {
    let tz = due.time_zone();
    let today = due.date();
    let (report_kind, start, end) = match kind {
        ScheduleKind::Daily { .. } => (ReportKind::Daily, today.yesterday()?, today),
        ScheduleKind::Weekly { .. } => (ReportKind::Weekly, today.checked_sub(7.days())?, today),
        ScheduleKind::Monthly { .. } => {
            let this = first_of_month(today);
            (ReportKind::Monthly, first_of_month(this.yesterday()?), this)
        }
    };
    let step = match report_kind {
        ReportKind::Weekly => Step::Days(7),
        ReportKind::Monthly => Step::Month,
        _ => Step::Days(1),
    };
    Ok(Period {
        kind: report_kind,
        start: day_start(start, tz)?,
        end: day_start(end, tz)?,
        step,
    })
}

/// `now` 之前（含）最近一次應觸發的時間。
pub fn latest_due(kind: ScheduleKind, now: &Zoned) -> Result<Zoned> {
    let tz = now.time_zone().clone();
    let today = now.date();
    let at = |date: Date, hour: u8, minute: u8| -> Result<Zoned> {
        Ok(date
            .at(hour as i8, minute as i8, 0, 0)
            .to_zoned(tz.clone())?)
    };
    Ok(match kind {
        ScheduleKind::Daily { hour, minute } => {
            let c = at(today, hour, minute)?;
            if c > *now {
                at(today.yesterday()?, hour, minute)?
            } else {
                c
            }
        }
        ScheduleKind::Weekly {
            weekday,
            hour,
            minute,
        } => {
            let current = today.weekday().to_monday_one_offset() as i64;
            let back = (current - weekday as i64).rem_euclid(7);
            let date = today.checked_sub(back.days())?;
            let c = at(date, hour, minute)?;
            if c > *now {
                at(date.checked_sub(7.days())?, hour, minute)?
            } else {
                c
            }
        }
        ScheduleKind::Monthly { hour, minute } => {
            let first = first_of_month(today);
            let c = at(first, hour, minute)?;
            if c > *now {
                at(first_of_month(first.yesterday()?), hour, minute)?
            } else {
                c
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn z(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    #[test]
    fn daily_due_and_period() {
        let kind = ScheduleKind::Daily { hour: 9, minute: 0 };
        let now = z("2026-11-13T08:00:00+08:00[Asia/Taipei]");
        let due = latest_due(kind, &now).unwrap();
        assert_eq!(due.to_string(), "2026-11-12T09:00:00+08:00[Asia/Taipei]");
        let p = scheduled_period(kind, &due).unwrap();
        assert_eq!(p.label(), "2026-11-11");
    }

    #[test]
    fn weekly_due() {
        // 2026-11-13 是週五；週一 09:00 → 2026-11-09。
        let kind = ScheduleKind::Weekly {
            weekday: 1,
            hour: 9,
            minute: 0,
        };
        let now = z("2026-11-13T10:00:00+08:00[Asia/Taipei]");
        let due = latest_due(kind, &now).unwrap();
        assert_eq!(due.date().to_string(), "2026-11-09");
        let p = scheduled_period(kind, &due).unwrap();
        assert_eq!(p.label(), "2026-11-02 – 2026-11-08");
    }

    #[test]
    fn monthly_due_and_label() {
        let kind = ScheduleKind::Monthly {
            hour: 0,
            minute: 30,
        };
        let now = z("2026-11-01T00:10:00+08:00[Asia/Taipei]");
        let due = latest_due(kind, &now).unwrap();
        assert_eq!(due.date().to_string(), "2026-10-01");
        let p = scheduled_period(kind, &due).unwrap();
        assert_eq!(p.label(), "2026-09");
    }

    #[test]
    fn previous_periods() {
        let now = z("2026-11-13T10:00:00+08:00[Asia/Taipei]");
        let prev = |r| manual_period(r, &now).unwrap().previous(&now).unwrap();
        let p = prev(ManualRange::LastMonth);
        assert_eq!(p.label(), "2026-09");
        let p = prev(ManualRange::Last7Days);
        assert_eq!(p.start.date().to_string(), "2026-10-31");
        assert_eq!(p.label(), "2026-10-31 – 2026-11-06");
        assert_eq!(p.end.to_string(), "2026-11-06T10:00:00+08:00[Asia/Taipei]");
        // 本月到現在 vs 上個月同一天同一時間為止。
        let p = prev(ManualRange::ThisMonth);
        assert_eq!(p.start.date().to_string(), "2026-10-01");
        assert_eq!(p.end.to_string(), "2026-10-13T10:00:00+08:00[Asia/Taipei]");
        let p = prev(ManualRange::Yesterday);
        assert_eq!(p.label(), "2026-11-11");
        // 今年到現在 vs 去年同一天同一時間為止。
        let p = prev(ManualRange::ThisYear);
        assert_eq!(p.start.date().to_string(), "2025-01-01");
        assert_eq!(p.end.to_string(), "2025-11-13T10:00:00+08:00[Asia/Taipei]");
        let between = |a, b| ManualRange::Between {
            since: jiff::civil::date(2026, 11, a),
            until: jiff::civil::date(2026, 11, b),
        };
        assert_eq!(prev(between(8, 10)).label(), "2026-11-05 – 2026-11-07");
        assert_eq!(prev(between(8, 8)).label(), "2026-11-07");
    }

    #[test]
    fn manual_ranges() {
        let now = z("2026-11-13T10:00:00+08:00[Asia/Taipei]");
        assert_eq!(
            manual_period(ManualRange::Today, &now).unwrap().label(),
            "2026-11-13"
        );
        assert_eq!(
            manual_period(ManualRange::LastMonth, &now).unwrap().label(),
            "2026-10"
        );
        assert_eq!(
            manual_period(ManualRange::ThisYear, &now).unwrap().label(),
            "2026-01-01 – 2026-11-13"
        );
        let custom = ManualRange::Between {
            since: jiff::civil::date(2026, 11, 8),
            until: jiff::civil::date(2026, 11, 10),
        };
        let p = manual_period(custom, &now).unwrap();
        assert_eq!(p.label(), "2026-11-08 – 2026-11-10");
        assert!(!p.is_partial(&now));
        assert_eq!(
            manual_period(ManualRange::Last7Days, &now).unwrap().label(),
            "2026-11-07 – 2026-11-13"
        );
        assert_eq!(
            manual_period(ManualRange::Last30Days, &now)
                .unwrap()
                .label(),
            "2026-10-15 – 2026-11-13"
        );
    }
}
