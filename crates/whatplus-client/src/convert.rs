//! 協定型別 ↔ Slint 結構。

use jiff::civil::Date;
use slint::{ModelRc, SharedString, VecModel};
use whatplus_proto::{
    Destination, Language, ManualRange, ModelListing, ReportContent, ScheduleKind,
};

use crate::{CheckItem, Content};

/// 介面上沒選到的模式也保留合理的預設值，切換過去時不會是空的。
const DEFAULT_TOP: u32 = 8;
const DEFAULT_MIN_COST: &str = "1";

pub fn content_to_ui(c: ReportContent) -> Content {
    let (mode, top, min_cost) = match c.models {
        ModelListing::Top(n) => (0, n, DEFAULT_MIN_COST.to_string()),
        ModelListing::All => (1, DEFAULT_TOP, DEFAULT_MIN_COST.to_string()),
        ModelListing::MinCost(v) => (2, DEFAULT_TOP, v.to_string()),
    };
    Content {
        totals: c.totals,
        by_tool: c.by_tool,
        by_model: c.by_model,
        by_machine: c.by_machine,
        top_projects: c.top_projects,
        tokens: c.tokens,
        compare: c.compare,
        model_mode: mode,
        model_top: top as i32,
        model_min_cost: min_cost.into(),
        model_expand: c.expand_models,
    }
}

/// 金額格式不對時送 0，由伺服器回報錯誤。
pub fn content_from_ui(c: &Content, filter: what_query::AnalysisFilter) -> ReportContent {
    let models = match c.model_mode {
        1 => ModelListing::All,
        2 => ModelListing::MinCost(c.model_min_cost.trim().parse().unwrap_or(0.0)),
        _ => ModelListing::Top(c.model_top.max(0) as u32),
    };
    ReportContent {
        totals: c.totals,
        by_tool: c.by_tool,
        by_model: c.by_model,
        by_machine: c.by_machine,
        top_projects: c.top_projects,
        tokens: c.tokens,
        compare: c.compare,
        models,
        expand_models: c.model_expand,
        filter,
    }
}

pub fn date_to_ui(d: Date) -> crate::Date {
    crate::Date {
        year: d.year() as i32,
        month: d.month() as i32,
        day: d.day() as i32,
    }
}

pub fn date_from_ui(d: &crate::Date) -> Option<Date> {
    Date::new(
        i16::try_from(d.year).ok()?,
        i8::try_from(d.month).ok()?,
        i8::try_from(d.day).ok()?,
    )
    .ok()
}

/// 把起訖日期排好順序；超過 `max_days` 天時保留後面的部分。
pub fn ordered_dates(a: Date, b: Date, max_days: i64) -> (Date, Date) {
    let (since, until) = if a <= b { (a, b) } else { (b, a) };
    let earliest = until
        .checked_sub(jiff::Span::new().days(max_days - 1))
        .unwrap_or(since);
    (since.max(earliest), until)
}

/// 立即發送的期間。`custom` 是自訂的起訖日期，排好順序並截到 `today` 為止。
pub fn range_from_index(i: i32, custom: (Option<Date>, Option<Date>), today: Date) -> ManualRange {
    match i {
        0 => ManualRange::Today,
        2 => ManualRange::Last7Days,
        3 => ManualRange::Last30Days,
        4 => ManualRange::ThisMonth,
        5 => ManualRange::LastMonth,
        6 => ManualRange::ThisYear,
        7 => {
            let pick = |d: Option<Date>| d.unwrap_or(today).min(today);
            let (since, until) =
                ordered_dates(pick(custom.0), pick(custom.1), ManualRange::MAX_DAYS);
            ManualRange::Between { since, until }
        }
        _ => ManualRange::Yesterday,
    }
}

/// 下拉選單順序：0 = English、1 = 繁體中文。
pub fn language_from_index(i: i32) -> Language {
    if i == 1 { Language::ZhTw } else { Language::En }
}

/// 頻道的次要說明：Server、頻道（與名稱不同時）、報告語言、是否停用。
fn destination_detail(d: &Destination, zh: bool) -> String {
    let mut parts = vec![d.guild_name.clone()];
    let channel = format!("#{}", d.channel_name);
    if channel != d.name {
        parts.push(channel);
    }
    parts.push(
        match d.language {
            Language::ZhTw => "繁體中文",
            _ => "English",
        }
        .into(),
    );
    if !d.enabled {
        parts.push(crate::i18n::pick(zh, "disabled", "已停用"));
    }
    parts.join(" · ")
}

/// 目的地勾選清單；保留 `checked` 中已勾選的 id。
pub fn destination_checks(dests: &[Destination], checked: &[i64], zh: bool) -> ModelRc<CheckItem> {
    let items: Vec<CheckItem> = dests
        .iter()
        .map(|d| CheckItem {
            id: d.id as i32,
            label: SharedString::from(d.name.as_str()),
            detail: destination_detail(d, zh).into(),
            checked: checked.contains(&d.id),
        })
        .collect();
    ModelRc::new(VecModel::from(items))
}

pub fn checked_ids(model: &ModelRc<CheckItem>) -> Vec<i64> {
    use slint::Model;
    model
        .iter()
        .filter(|c| c.checked)
        .map(|c| c.id as i64)
        .collect()
}

pub fn checked_names(model: &ModelRc<CheckItem>) -> Vec<String> {
    use slint::Model;
    model
        .iter()
        .filter(|c| c.checked)
        .map(|c| c.label.to_string())
        .collect()
}

const WEEKDAYS_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const WEEKDAYS_ZH: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

pub fn schedule_summary(kind: ScheduleKind, zh: bool) -> String {
    match kind {
        ScheduleKind::Daily { hour, minute } => {
            if zh {
                format!("每天 {hour:02}:{minute:02}")
            } else {
                format!("Daily at {hour:02}:{minute:02}")
            }
        }
        ScheduleKind::Weekly {
            weekday,
            hour,
            minute,
        } => {
            let i = (weekday.clamp(1, 7) - 1) as usize;
            if zh {
                format!("每週{} {hour:02}:{minute:02}", WEEKDAYS_ZH[i])
            } else {
                format!("Weekly on {} at {hour:02}:{minute:02}", WEEKDAYS_EN[i])
            }
        }
        ScheduleKind::Monthly { hour, minute } => {
            if zh {
                format!("每月 1 日 {hour:02}:{minute:02}")
            } else {
                format!("Monthly on the 1st at {hour:02}:{minute:02}")
            }
        }
    }
}

/// 表單欄位 → ScheduleKind。
pub fn schedule_kind(kind_index: i32, weekday_index: i32, hour: i32, minute: i32) -> ScheduleKind {
    let hour = hour.clamp(0, 23) as u8;
    let minute = minute.clamp(0, 59) as u8;
    match kind_index {
        1 => ScheduleKind::Weekly {
            weekday: (weekday_index.clamp(0, 6) + 1) as u8,
            hour,
            minute,
        },
        2 => ScheduleKind::Monthly { hour, minute },
        _ => ScheduleKind::Daily { hour, minute },
    }
}

/// ScheduleKind → (kind_index, weekday_index, hour, minute)。
pub fn schedule_fields(kind: ScheduleKind) -> (i32, i32, i32, i32) {
    match kind {
        ScheduleKind::Daily { hour, minute } => (0, 0, hour as i32, minute as i32),
        ScheduleKind::Weekly {
            weekday,
            hour,
            minute,
        } => (1, weekday as i32 - 1, hour as i32, minute as i32),
        ScheduleKind::Monthly { hour, minute } => (2, 0, hour as i32, minute as i32),
    }
}

pub fn strings(items: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    let v: Vec<SharedString> = items.into_iter().map(SharedString::from).collect();
    ModelRc::new(VecModel::from(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_range_is_ordered_and_capped() {
        let d = jiff::civil::date;
        let today = d(2026, 12, 25);
        let range = |a, b| range_from_index(7, (Some(a), Some(b)), today);
        let between = |since, until| ManualRange::Between { since, until };
        assert_eq!(
            range(d(2026, 12, 16), d(2026, 12, 10)),
            between(d(2026, 12, 10), d(2026, 12, 16))
        );
        assert_eq!(
            range(d(2026, 12, 20), d(2027, 1, 5)),
            between(d(2026, 12, 20), today)
        );
        let long = range(d(2020, 1, 1), today);
        assert_eq!(long, between(d(2025, 12, 25), today));
        assert!(long.validate().is_ok());
    }

    #[test]
    fn schedule_round_trip() {
        for kind in [
            ScheduleKind::Daily { hour: 9, minute: 5 },
            ScheduleKind::Weekly {
                weekday: 7,
                hour: 23,
                minute: 59,
            },
            ScheduleKind::Monthly { hour: 0, minute: 0 },
        ] {
            let (k, w, h, m) = schedule_fields(kind);
            assert_eq!(schedule_kind(k, w, h, m), kind);
        }
        assert_eq!(
            schedule_summary(
                ScheduleKind::Weekly {
                    weekday: 1,
                    hour: 9,
                    minute: 0
                },
                true
            ),
            "每週一 09:00"
        );
    }
}
