//! 把分析頁的查詢結果轉成表格；列的順序和查詢結果相同。

use jiff::tz::TimeZone;
use what_core::{GroupSummary, ModelUsage, Source};
use what_query::{BlockView, HourPeriod, PeriodReport};

use super::table::{Table, Value, col, row, total_columns, total_values};

fn models(list: &[ModelUsage]) -> Value {
    let names: Vec<&str> = list.iter().map(|m| m.model.as_str()).collect();
    Value::text(names.join(", "))
}

fn sources(list: impl IntoIterator<Item = Source>) -> Value {
    let names: Vec<&str> = list.into_iter().map(Source::display_name).collect();
    Value::text(names.join(", "))
}

pub fn periods(report: &PeriodReport) -> Table {
    Table {
        en: "Usage report",
        zh: "用量報表",
        columns: row([
            vec![
                col("period_start", "Period start", "期間開始"),
                col("models", "Models", "模型"),
            ],
            total_columns(),
        ]),
        rows: report
            .rows
            .iter()
            .map(|p| {
                row([
                    vec![Value::Date(p.start), models(&p.models)],
                    total_values(&p.totals),
                ])
            })
            .collect(),
    }
}

pub fn hours(hours: &[HourPeriod]) -> Table {
    Table {
        en: "Hourly report",
        zh: "每小時報表",
        columns: row([
            vec![
                col("date", "Date", "日期"),
                col("hour", "Hour", "小時"),
                col("models", "Models", "模型"),
            ],
            total_columns(),
        ]),
        rows: hours
            .iter()
            .map(|h| {
                row([
                    vec![
                        Value::Date(h.date),
                        Value::Int(h.hour.into()),
                        models(&h.models),
                    ],
                    total_values(&h.totals),
                ])
            })
            .collect(),
    }
}

pub fn projects(projects: &[GroupSummary], session_counts: &[u64], tz: &TimeZone) -> Table {
    Table {
        en: "Projects",
        zh: "專案",
        columns: row([
            vec![
                col("project", "Project", "專案"),
                col("tools", "Tools", "工具"),
                col("sessions", "Sessions", "Session 數"),
                col("first_activity", "First activity", "最初活動"),
                col("last_activity", "Last activity", "最後活動"),
                col("models", "Models", "模型"),
            ],
            total_columns(),
        ]),
        rows: projects
            .iter()
            .enumerate()
            .map(|(i, p)| {
                row([
                    vec![
                        Value::text(&p.key),
                        sources(p.sources.iter().copied()),
                        Value::Int(session_counts.get(i).copied().unwrap_or(0)),
                        Value::local(p.first_activity, tz),
                        Value::local(p.last_activity, tz),
                        models(&p.models),
                    ],
                    total_values(&p.totals),
                ])
            })
            .collect(),
    }
}

pub fn sessions(sessions: &[GroupSummary], tz: &TimeZone) -> Table {
    Table {
        en: "Sessions",
        zh: "Session",
        columns: row([
            vec![
                col("first_activity", "First activity", "最初活動"),
                col("last_activity", "Last activity", "最後活動"),
                col("duration_minutes", "Minutes", "分鐘"),
                col("project", "Project", "專案"),
                col("tools", "Tools", "工具"),
                col("models", "Models", "模型"),
            ],
            total_columns(),
        ]),
        rows: sessions
            .iter()
            .map(|s| {
                let seconds = s.last_activity.duration_since(s.first_activity).as_secs();
                row([
                    vec![
                        Value::local(s.first_activity, tz),
                        Value::local(s.last_activity, tz),
                        Value::Int(seconds.max(0) as u64 / 60),
                        Value::text(&s.project),
                        sources(s.sources.iter().copied()),
                        models(&s.models),
                    ],
                    total_values(&s.totals),
                ])
            })
            .collect(),
    }
}

pub fn blocks<'a>(
    blocks: impl IntoIterator<Item = (Source, &'a BlockView)>,
    tz: &TimeZone,
) -> Table {
    Table {
        en: "Billing blocks",
        zh: "計費區塊",
        columns: row([
            vec![
                col("tool", "Tool", "工具"),
                col("block_start", "Block start", "區塊開始"),
                col("block_end", "Block end", "區塊結束"),
                col("active", "In progress", "進行中"),
                col("active_minutes", "Active minutes", "使用分鐘"),
                col("cost_per_hour_usd", "Cost / hour", "每小時費用"),
                col("models", "Models", "模型"),
            ],
            total_columns(),
        ]),
        rows: blocks
            .into_iter()
            .map(|(source, v)| {
                let b = &v.block;
                let minutes = match (b.first_activity, b.last_activity) {
                    (Some(f), Some(l)) => l.duration_since(f).as_secs().max(0) as u64 / 60,
                    _ => 0,
                };
                row([
                    vec![
                        Value::text(source.display_name()),
                        Value::local(b.start, tz),
                        Value::local(b.end, tz),
                        Value::flag(b.is_active),
                        Value::Int(minutes),
                        v.burn
                            .map(|r| Value::Usd(r.cost_per_hour))
                            .unwrap_or(Value::Empty),
                        Value::text(b.models.join(", ")),
                    ],
                    total_values(&b.totals),
                ])
            })
            .collect(),
    }
}
