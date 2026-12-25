//! 總覽的範圍：快速選擇（今天、7／14／30／90 天、本月、上個月、今年）或自訂日期區間。
//! 範圍只有一天（今天或自訂同一天）時，圖表改成每小時。

use jiff::civil::Date;
use slint::ComponentHandle;
use what_query::{AnalysisQuery, MAX_OVERVIEW_DAYS, RangePreset};

use super::common::{Vc, strings};
use super::format;
use crate::{AppWindow, OverviewData};

/// 預設選「最近 30 天」。
pub const DEFAULT_INDEX: usize = 3;

/// (英文, 中文, 範圍)；最後一個 `None` 是自訂區間。
fn options() -> [(&'static str, &'static str, Option<RangePreset>); 9] {
    let today = jiff::Zoned::now().date();
    [
        ("Today", "今天", Some(RangePreset::LastDays(1))),
        ("7 days", "7 天", Some(RangePreset::LastDays(7))),
        ("14 days", "14 天", Some(RangePreset::LastDays(14))),
        ("30 days", "30 天", Some(RangePreset::LastDays(30))),
        ("90 days", "90 天", Some(RangePreset::LastDays(90))),
        ("This month", "本月", Some(RangePreset::ThisMonth)),
        ("Last month", "上個月", Some(RangePreset::LastMonth)),
        ("This year", "今年", Some(RangePreset::this_year(today))),
        ("Custom", "自訂", None),
    ]
}

/// 自訂區間的預設值：最近 30 天（以本機日期為準）。
pub fn init(ui: &AppWindow, zh: bool) {
    let data = ui.global::<OverviewData>();
    let today = jiff::Zoned::now().date();
    let since = today
        .checked_sub(jiff::Span::new().days(29))
        .unwrap_or(today);
    data.set_custom_since(to_ui(since));
    data.set_custom_until(to_ui(today));
    data.set_range_index(DEFAULT_INDEX as i32);
    set_labels(ui, zh);
}

pub fn set_labels(ui: &AppWindow, zh: bool) {
    ui.global::<OverviewData>().set_range_options(strings(
        options()
            .iter()
            .map(|(en, z, _)| if zh { z } else { en }.to_string()),
    ));
}

/// 目前選取的範圍。自訂區間會把頭尾排好，並限制在 366 天內。
pub fn current(ui: &AppWindow) -> RangePreset {
    let data = ui.global::<OverviewData>();
    let all = options();
    let index = (data.get_range_index().max(0) as usize).min(all.len() - 1);
    all[index].2.unwrap_or_else(|| {
        custom(
            from_ui(&data.get_custom_since()),
            from_ui(&data.get_custom_until()),
        )
    })
}

fn custom(a: Option<Date>, b: Option<Date>) -> RangePreset {
    let today = jiff::Zoned::now().date();
    let (a, b) = (a.unwrap_or(today), b.unwrap_or(today));
    let (since, until) = if a <= b { (a, b) } else { (b, a) };
    let earliest = until
        .checked_sub(jiff::Span::new().days(MAX_OVERVIEW_DAYS - 1))
        .unwrap_or(since);
    RangePreset::Between {
        since: since.max(earliest),
        until,
    }
}

/// 最近 N 天只送天數（舊版伺服器也看得懂）；其他範圍另外帶 `range`，
/// 並附上約略的天數，讓舊版伺服器至少回傳長度相近的資料。
pub fn query(range: RangePreset) -> AnalysisQuery {
    match range {
        RangePreset::LastDays(days) => AnalysisQuery::Overview {
            range_days: days,
            range: None,
        },
        other => AnalysisQuery::Overview {
            range_days: other
                .days(jiff::Zoned::now().date())
                .unwrap_or(30)
                .clamp(1, MAX_OVERVIEW_DAYS) as u32,
            range: Some(other),
        },
    }
}

/// 卡片與圖表標題用的範圍名稱。
pub fn label(range: RangePreset, vc: &Vc) -> String {
    match range {
        r if r == RangePreset::this_year(vc.now.to_zoned(vc.tz.clone()).date()) => {
            vc.t("This year", "今年")
        }
        RangePreset::LastDays(1) => vc.t("Today", "今天"),
        RangePreset::LastDays(n) => vc.t(&format!("Last {n} days"), &format!("最近 {n} 天")),
        RangePreset::ThisMonth => vc.t("This month", "本月"),
        RangePreset::LastMonth => vc.t("Last month", "上個月"),
        RangePreset::LastMonths(n) => {
            vc.t(&format!("Last {n} months"), &format!("最近 {n} 個月"))
        }
        RangePreset::All => vc.t("All time", "全部"),
        RangePreset::Between { since, until } if since == until => {
            format::date_long(since, vc.zh)
        }
        RangePreset::Between { since, until } => {
            let fmt = |d: Date| {
                if since.year() == until.year() {
                    d.strftime("%m/%d").to_string()
                } else {
                    d.strftime("%Y/%m/%d").to_string()
                }
            };
            format!("{} – {}", fmt(since), fmt(until))
        }
    }
}

/// 範圍（截到今天為止）是否只有一天；這時圖表改成每小時。
pub fn single_day(range: RangePreset, today: Date) -> bool {
    let (since, until) = range.bounds(today);
    let end = until.unwrap_or(today).min(today);
    since.unwrap_or(end).min(end) == end
}

/// 伺服器回傳的每日序列是否涵蓋要求的範圍；舊版伺服器會忽略 `range`，只回傳最近 N 天。
pub fn matches(range: RangePreset, today: Date, first: Option<Date>, last: Option<Date>) -> bool {
    let (since, until) = range.bounds(today);
    let end = until.unwrap_or(today).min(today);
    let start = since.unwrap_or(end).min(end);
    first == Some(start) && last == Some(end)
}

fn to_ui(d: Date) -> crate::Date {
    crate::Date {
        year: d.year() as i32,
        month: d.month() as i32,
        day: d.day() as i32,
    }
}

fn from_ui(d: &crate::Date) -> Option<Date> {
    Date::new(
        i16::try_from(d.year).ok()?,
        i8::try_from(d.month).ok()?,
        i8::try_from(d.day).ok()?,
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn custom_orders_and_caps() {
        let r = custom(Some(date(2026, 11, 20)), Some(date(2026, 11, 1)));
        assert_eq!(
            r,
            RangePreset::Between {
                since: date(2026, 11, 1),
                until: date(2026, 11, 20)
            }
        );
        let r = custom(Some(date(2020, 1, 1)), Some(date(2026, 11, 20)));
        assert_eq!(r.days(date(2026, 11, 20)), Some(MAX_OVERVIEW_DAYS));
    }

    #[test]
    fn old_server_detection() {
        let today = date(2026, 11, 12);
        let last_month = RangePreset::LastMonth;
        assert!(matches(
            last_month,
            today,
            Some(date(2026, 10, 1)),
            Some(date(2026, 10, 31))
        ));
        // 舊版伺服器回傳最近 31 天。
        assert!(!matches(
            last_month,
            today,
            Some(date(2026, 10, 13)),
            Some(today)
        ));
        let future = RangePreset::Between {
            since: date(2026, 11, 10),
            until: date(2026, 11, 30),
        };
        assert!(matches(future, today, Some(date(2026, 11, 10)), Some(today)));
    }

    #[test]
    fn labels_and_queries() {
        let vc = Vc {
            zh: true,
            tz: jiff::tz::TimeZone::UTC,
            now: jiff::Timestamp::UNIX_EPOCH,
        };
        let between = RangePreset::Between {
            since: date(2026, 11, 5),
            until: date(2026, 12, 4),
        };
        assert_eq!(label(between, &vc), "11/05 – 12/04");
        // vc 的今天是 1970-01-01。
        assert_eq!(label(RangePreset::this_year(date(1970, 1, 1)), &vc), "今年");
        assert_eq!(label(RangePreset::LastDays(7), &vc), "最近 7 天");
        assert_eq!(label(RangePreset::LastDays(1), &vc), "今天");
        let today = date(2026, 12, 6);
        assert!(single_day(RangePreset::LastDays(1), today));
        assert!(single_day(
            RangePreset::Between {
                since: date(2026, 12, 3),
                until: date(2026, 12, 3)
            },
            today
        ));
        // 從今天到未來的區間，截到今天後也只剩一天。
        assert!(single_day(
            RangePreset::Between {
                since: today,
                until: date(2026, 12, 9)
            },
            today
        ));
        assert!(!single_day(RangePreset::LastDays(7), today));
        assert_eq!(
            query(RangePreset::LastDays(7)),
            AnalysisQuery::Overview {
                range_days: 7,
                range: None
            }
        );
        let AnalysisQuery::Overview { range_days, range } = query(between) else {
            panic!()
        };
        assert_eq!((range_days, range), (30, Some(between)));
    }
}
