//! 查詢條件：時區、一週起始日、現在時間，以及報表期間範圍。

use jiff::{
    Timestamp,
    civil::{Date, Weekday},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};
use what_core::{Granularity, report};

/// 查詢共用的條件。
#[derive(Debug, Clone)]
pub struct QueryContext {
    pub tz: TimeZone,
    pub week_start: Weekday,
    pub now: Timestamp,
}

impl QueryContext {
    pub fn today(&self) -> Date {
        report::local_date(self.now, &self.tz)
    }

    /// 某天的 00:00（本地時間）；時區換算失敗時用 UTC。
    pub fn start_of(&self, date: Date) -> Timestamp {
        date.to_zoned(self.tz.clone())
            .map(|z| z.timestamp())
            .unwrap_or_else(|_| {
                date.to_zoned(TimeZone::UTC)
                    .map(|z| z.timestamp())
                    .unwrap_or(Timestamp::UNIX_EPOCH)
            })
    }

    /// 本週第一天。
    pub fn week_start_date(&self) -> Date {
        report::period_start(self.today(), Granularity::Weekly, self.week_start)
    }
}

/// 報表期間範圍。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "count", rename_all = "snake_case")]
pub enum RangePreset {
    LastDays(u32),
    ThisMonth,
    /// 上個月（整個月）。
    LastMonth,
    LastMonths(u32),
    All,
    /// 指定的日期區間（含頭尾）。
    Between { since: Date, until: Date },
}

impl RangePreset {
    /// 轉成 (since, until)；`None` 代表不限。
    pub fn bounds(self, today: Date) -> (Option<Date>, Option<Date>) {
        match self {
            RangePreset::LastDays(days) => {
                let since = today
                    .checked_sub(jiff::Span::new().days(i64::from(days.max(1)) - 1))
                    .ok();
                (since, Some(today))
            }
            RangePreset::ThisMonth => (Some(today.first_of_month()), Some(today)),
            RangePreset::LastMonth => {
                let first = today.first_of_month();
                let since = first.checked_sub(jiff::Span::new().months(1)).ok();
                let until = first.yesterday().ok();
                (since, until)
            }
            RangePreset::LastMonths(months) => {
                let since = today
                    .first_of_month()
                    .checked_sub(jiff::Span::new().months(i64::from(months.max(1)) - 1))
                    .ok();
                (since, Some(today))
            }
            RangePreset::All => (None, Some(today)),
            RangePreset::Between { since, until } => (Some(since), Some(until)),
        }
    }

    /// 今年 1 月 1 日到今天。用日期區間表示，舊版伺服器也看得懂。
    pub fn this_year(today: Date) -> Self {
        RangePreset::Between {
            since: today.first_of_year(),
            until: today,
        }
    }

    /// 範圍的天數（含頭尾）；不限起點時為 `None`。
    pub fn days(self, today: Date) -> Option<i64> {
        match self.bounds(today) {
            (Some(since), Some(until)) => Some((until - since).get_days() as i64 + 1),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn this_year_starts_on_january_first() {
        assert_eq!(
            RangePreset::this_year(date(2026, 11, 12)).bounds(date(2026, 11, 12)),
            (Some(date(2026, 1, 1)), Some(date(2026, 11, 12)))
        );
        assert_eq!(
            RangePreset::this_year(date(2028, 12, 31)).days(date(2028, 12, 31)),
            Some(366)
        );
    }

    #[test]
    fn range_bounds() {
        let today = date(2026, 11, 12);
        assert_eq!(
            RangePreset::LastDays(7).bounds(today),
            (Some(date(2026, 11, 6)), Some(today))
        );
        assert_eq!(
            RangePreset::LastMonths(3).bounds(today),
            (Some(date(2026, 9, 1)), Some(today))
        );
        assert_eq!(RangePreset::All.bounds(today), (None, Some(today)));
        assert_eq!(
            RangePreset::LastMonth.bounds(today),
            (Some(date(2026, 10, 1)), Some(date(2026, 10, 31)))
        );
        assert_eq!(
            RangePreset::LastMonth.bounds(date(2026, 1, 5)),
            (Some(date(2025, 12, 1)), Some(date(2025, 12, 31)))
        );
        let between = RangePreset::Between {
            since: date(2026, 10, 20),
            until: date(2026, 11, 2),
        };
        assert_eq!(
            between.bounds(today),
            (Some(date(2026, 10, 20)), Some(date(2026, 11, 2)))
        );
        assert_eq!(between.days(today), Some(14));
        assert_eq!(RangePreset::LastDays(7).days(today), Some(7));
        assert_eq!(RangePreset::All.days(today), None);
        let json = serde_json::to_string(&between).unwrap();
        assert_eq!(serde_json::from_str::<RangePreset>(&json).unwrap(), between);
    }
}
