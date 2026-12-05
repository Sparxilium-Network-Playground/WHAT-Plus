//! 各分析頁的計算（純函式）。

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use what_core::{
    Granularity, GroupSummary, HourSummary, ModelUsage, PeriodSummary, RecordFilter, Source, UsageRecord,
    UsageTotals,
    blocks::{self, BurnRate, Projection, SessionBlock},
    report,
};

use crate::range::{QueryContext, RangePreset};

fn filter_for(sources: &[Source], since: Option<Date>, until: Option<Date>) -> RecordFilter {
    RecordFilter {
        sources: sources.iter().copied().collect(),
        since,
        until,
    }
}

// ───────────────────────────── 總覽 ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub today: UsageTotals,
    pub this_week: UsageTotals,
    pub this_month: UsageTotals,
    pub range: UsageTotals,
    /// 範圍內每日序列（連續，含 0）。
    pub daily_series: Vec<PeriodSummary>,
    /// 範圍內各模型，成本由高到低。
    pub models: Vec<ModelUsage>,
    /// 範圍內各來源。
    pub per_source: Vec<(Source, UsageTotals)>,
    /// 範圍只有一天時，那一天每小時的序列（24 筆）；其他範圍為空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hourly_series: Vec<HourSummary>,
}

pub fn overview(
    records: &[UsageRecord],
    sources: &[Source],
    ctx: &QueryContext,
    range: RangePreset,
) -> Overview {
    let today = ctx.today();
    let (since, until) = range.bounds(today);
    // 每日圖畫到範圍的最後一天，但不超過今天。
    let last = until.unwrap_or(today).min(today);
    let in_range = filter_for(sources, since, until).apply(records, &ctx.tz);
    let all_sources = filter_for(sources, None, None);

    let week_start = ctx.week_start_date();
    let month_start = today.first_of_month();
    let mut today_totals = UsageTotals::default();
    let mut week = UsageTotals::default();
    let mut month = UsageTotals::default();
    for record in records.iter().filter(|r| all_sources.matches(r, &ctx.tz)) {
        let date = report::local_date(record.timestamp, &ctx.tz);
        if date > today {
            continue;
        }
        if date == today {
            today_totals.add_record(record);
        }
        if date >= week_start {
            week.add_record(record);
        }
        if date >= month_start {
            month.add_record(record);
        }
    }

    let summaries = report::summarize_periods(
        in_range.iter().copied(),
        Granularity::Daily,
        &ctx.tz,
        ctx.week_start,
    );
    let first = since.unwrap_or(last).min(last);
    let daily_series =
        report::continuous_series(&summaries, Granularity::Daily, ctx.week_start, first, last);
    let hourly_series = if first == last {
        report::hourly_series(in_range.iter().copied(), &ctx.tz, last)
    } else {
        Vec::new()
    };
    let per_source = Source::ALL
        .iter()
        .filter(|s| sources.is_empty() || sources.contains(s))
        .map(|s| {
            (
                *s,
                UsageTotals::from_records(in_range.iter().copied().filter(|r| r.source == *s)),
            )
        })
        .collect();
    Overview {
        today: today_totals,
        this_week: week,
        this_month: month,
        range: UsageTotals::from_records(in_range.iter().copied()),
        daily_series,
        models: report::summarize_models(in_range.iter().copied()),
        per_source,
        hourly_series,
    }
}

// ───────────────────────────── 期間報表 ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeriodReport {
    pub granularity: Granularity,
    /// 有用量的期間，由新到舊（表格用）。
    pub rows: Vec<PeriodSummary>,
    /// 連續序列，由舊到新（圖表用）。
    pub series: Vec<PeriodSummary>,
    pub totals: UsageTotals,
}

pub fn period_report(
    records: &[UsageRecord],
    sources: &[Source],
    ctx: &QueryContext,
    granularity: Granularity,
    range: RangePreset,
) -> PeriodReport {
    let today = ctx.today();
    let (since, until) = range.bounds(today);
    let kept = filter_for(sources, since, until).apply(records, &ctx.tz);
    let summaries =
        report::summarize_periods(kept.iter().copied(), granularity, &ctx.tz, ctx.week_start);
    let from = since
        .or_else(|| summaries.first().map(|s| s.start))
        .unwrap_or(today);
    let to = until.unwrap_or(today);
    let series = report::continuous_series(&summaries, granularity, ctx.week_start, from, to);
    let mut rows = summaries;
    rows.reverse();
    PeriodReport {
        granularity,
        rows,
        series,
        totals: UsageTotals::from_records(kept.iter().copied()),
    }
}

// ───────────────────────────── 每小時報表 ─────────────────────────────

/// 某一天的某一小時（伺服器時區）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HourPeriod {
    pub date: Date,
    pub hour: u8,
    pub totals: UsageTotals,
    /// 依成本由高到低排序。
    pub models: Vec<ModelUsage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HourlyReport {
    /// 有用量的小時，由新到舊（表格用）。
    pub rows: Vec<HourPeriod>,
    /// 範圍內每天 24 小時的連續序列，由舊到新（圖表用）；結束日超過今天時只到今天。
    pub series: Vec<HourPeriod>,
    pub totals: UsageTotals,
}

pub fn hourly_report(
    records: &[UsageRecord],
    sources: &[Source],
    ctx: &QueryContext,
    range: RangePreset,
) -> HourlyReport {
    let today = ctx.today();
    let (since, until) = range.bounds(today);
    let last = until.unwrap_or(today).min(today);
    let first = since.unwrap_or(last).min(last);
    let kept = filter_for(sources, Some(first), Some(last)).apply(records, &ctx.tz);
    let series: Vec<HourPeriod> =
        report::summarize_hours(kept.iter().copied(), &ctx.tz, first, last)
            .into_iter()
            .map(|(date, h)| HourPeriod {
                date,
                hour: h.hour,
                totals: h.totals,
                models: h.models,
            })
            .collect();
    let rows = series
        .iter()
        .rev()
        .filter(|h| h.totals.requests > 0)
        .cloned()
        .collect();
    HourlyReport {
        rows,
        series,
        totals: UsageTotals::from_records(kept.iter().copied()),
    }
}

// ───────────────────────────── Session／專案 ─────────────────────────────

/// Session 彙總，最近活動的在前。
pub fn sessions(
    records: &[UsageRecord],
    sources: &[Source],
    ctx: &QueryContext,
    range: RangePreset,
) -> Vec<GroupSummary> {
    let (since, until) = range.bounds(ctx.today());
    let mut out =
        report::summarize_sessions(filter_for(sources, since, until).apply(records, &ctx.tz));
    out.sort_by_key(|s| std::cmp::Reverse(s.last_activity));
    out
}

/// 專案彙總，成本由高到低。
pub fn projects(
    records: &[UsageRecord],
    sources: &[Source],
    ctx: &QueryContext,
    range: RangePreset,
) -> Vec<GroupSummary> {
    let (since, until) = range.bounds(ctx.today());
    let mut out =
        report::summarize_projects(filter_for(sources, since, until).apply(records, &ctx.tz));
    out.sort_by(|a, b| b.totals.cost_usd.total_cmp(&a.totals.cost_usd));
    out
}

// ───────────────────────────── 計費區塊 ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockView {
    pub block: SessionBlock,
    pub burn: Option<BurnRate>,
    pub projection: Option<Projection>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlocksReport {
    pub source: Source,
    /// 由新到舊，不含閒置區塊。
    pub blocks: Vec<BlockView>,
    pub active: Option<BlockView>,
    /// 用於進度條的 token 上限（歷史最大區塊）；0 代表無資料。
    pub token_limit: u64,
}

pub fn blocks_report(
    records: &[UsageRecord],
    source: Source,
    ctx: &QueryContext,
    block_hours: f64,
    max_blocks: usize,
) -> BlocksReport {
    let all = blocks::identify_blocks(
        records.iter().filter(|r| r.source == source),
        block_hours,
        ctx.now,
    );
    let token_limit = blocks::max_block_tokens(&all);
    let view = |block: SessionBlock| BlockView {
        burn: blocks::burn_rate(&block),
        projection: blocks::project_block(&block, ctx.now),
        block,
    };
    let mut views: Vec<BlockView> = all.into_iter().filter(|b| !b.is_gap).map(view).collect();
    views.reverse();
    views.truncate(max_blocks);
    let active = views.iter().find(|v| v.block.is_active).cloned();
    BlocksReport {
        source,
        blocks: views,
        active,
        token_limit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::{Weekday, date};
    use jiff::tz::TimeZone;
    use what_core::test_support::record;

    pub(crate) fn ctx(now: &str) -> QueryContext {
        QueryContext {
            tz: TimeZone::UTC,
            week_start: Weekday::Monday,
            now: now.parse().unwrap(),
        }
    }

    #[test]
    fn hourly_report_rows_and_series() {
        let records = vec![
            record(Source::ClaudeCode, "2026-11-10T05:00:00Z", "a", 9.0),
            record(Source::ClaudeCode, "2026-11-11T23:00:00Z", "a", 1.0),
            record(Source::Codex, "2026-11-12T03:15:00Z", "b", 2.0),
            record(Source::Codex, "2026-11-12T03:45:00Z", "b", 4.0),
        ];
        let now = ctx("2026-11-12T12:00:00Z");
        let out = hourly_report(&records, &[Source::Codex], &now, RangePreset::LastDays(1));
        assert_eq!(out.series.len(), 24);
        assert_eq!(out.rows.len(), 1);
        assert_eq!((out.rows[0].hour, out.rows[0].totals.cost_usd), (3, 6.0));
        let two = hourly_report(&records, &[], &now, RangePreset::LastDays(2));
        assert_eq!(two.series.len(), 48);
        assert_eq!(two.totals.cost_usd, 7.0);
        // 由新到舊
        assert_eq!(two.rows[0].date, date(2026, 11, 12));
        assert_eq!((two.rows[1].date, two.rows[1].hour), (date(2026, 11, 11), 23));
    }

    #[test]
    fn single_day_overview_has_hourly_series() {
        let records = vec![
            record(Source::ClaudeCode, "2026-11-11T23:00:00Z", "a", 1.0),
            record(Source::ClaudeCode, "2026-11-12T03:15:00Z", "a", 2.0),
            record(Source::Codex, "2026-11-12T10:40:00Z", "b", 4.0),
        ];
        let now = ctx("2026-11-12T12:00:00Z");
        let today = overview(&records, &[], &now, RangePreset::LastDays(1));
        assert_eq!(today.hourly_series.len(), 24);
        assert_eq!(today.hourly_series[3].totals.cost_usd, 2.0);
        assert_eq!(today.hourly_series[10].totals.cost_usd, 4.0);
        assert_eq!(today.range.cost_usd, 6.0);
        let yesterday = RangePreset::Between {
            since: date(2026, 11, 11),
            until: date(2026, 11, 11),
        };
        let out = overview(&records, &[], &now, yesterday);
        assert_eq!(out.hourly_series[23].totals.cost_usd, 1.0);
        let week = overview(&records, &[], &now, RangePreset::LastDays(7));
        assert!(week.hourly_series.is_empty());
    }

    #[test]
    fn overview_totals() {
        let records = vec![
            record(Source::ClaudeCode, "2026-10-31T10:00:00Z", "a", 1.0),
            record(Source::ClaudeCode, "2026-11-09T10:00:00Z", "a", 2.0), // 週一
            record(Source::Codex, "2026-11-12T10:00:00Z", "b", 4.0),
        ];
        let out = overview(
            &records,
            &[],
            &ctx("2026-11-12T12:00:00Z"),
            RangePreset::LastDays(30),
        );
        assert_eq!(out.today.cost_usd, 4.0);
        assert_eq!(out.this_week.cost_usd, 6.0);
        assert_eq!(out.this_month.cost_usd, 6.0);
        assert_eq!(out.range.cost_usd, 7.0);
        assert_eq!(out.daily_series.len(), 30);
        assert_eq!(out.models[0].model, "b");

        let claude_only = overview(
            &records,
            &[Source::ClaudeCode],
            &ctx("2026-11-12T12:00:00Z"),
            RangePreset::LastDays(30),
        );
        assert_eq!(claude_only.today.cost_usd, 0.0);
        assert_eq!(claude_only.per_source.len(), 1);

        // 上個月：範圍只含 10 月，每日圖畫到 10/31。
        let last_month = overview(&records, &[], &ctx("2026-11-12T12:00:00Z"), RangePreset::LastMonth);
        assert_eq!(last_month.range.cost_usd, 1.0);
        assert_eq!(last_month.daily_series.len(), 31);
        assert_eq!(last_month.daily_series.last().unwrap().start, date(2026, 10, 31));
        assert_eq!(last_month.this_week.cost_usd, 6.0, "今天／本週／本月不受範圍影響");

        // 自訂區間超過今天時只畫到今天。
        let between = RangePreset::Between {
            since: date(2026, 11, 10),
            until: date(2026, 11, 20),
        };
        let out = overview(&records, &[], &ctx("2026-11-12T12:00:00Z"), between);
        assert_eq!(out.daily_series.len(), 3);
        assert_eq!(out.range.cost_usd, 4.0);
    }

    #[test]
    fn period_report_orders_rows_and_series() {
        let records = vec![
            record(Source::ClaudeCode, "2026-09-15T10:00:00Z", "a", 1.0),
            record(Source::ClaudeCode, "2026-11-01T10:00:00Z", "a", 2.0),
        ];
        let out = period_report(
            &records,
            &[],
            &ctx("2026-11-12T12:00:00Z"),
            Granularity::Monthly,
            RangePreset::All,
        );
        assert_eq!(out.rows.len(), 2);
        assert_eq!(out.rows[0].start, date(2026, 11, 1), "表格由新到舊");
        assert_eq!(out.series.len(), 3, "圖表補上沒有用量的 10 月");
        assert_eq!(out.totals.cost_usd, 3.0);
    }

    #[test]
    fn blocks_report_finds_active_block() {
        let records = vec![
            record(Source::ClaudeCode, "2026-11-12T01:00:00Z", "a", 1.0),
            record(Source::ClaudeCode, "2026-11-12T10:10:00Z", "a", 1.0),
            record(Source::ClaudeCode, "2026-11-12T11:00:00Z", "a", 1.0),
            record(Source::Codex, "2026-11-12T11:00:00Z", "b", 1.0),
        ];
        let out = blocks_report(
            &records,
            Source::ClaudeCode,
            &ctx("2026-11-12T12:00:00Z"),
            5.0,
            50,
        );
        assert_eq!(out.blocks.len(), 2);
        let active = out.active.expect("active block");
        assert_eq!(active.block.totals.requests, 2);
        assert!(active.projection.is_some());
        assert_eq!(out.token_limit, 30, "上限取歷史（非進行中）最大區塊");
    }
}
