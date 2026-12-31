//! 各分析頁的「匯出 CSV」：把目前的查詢結果（同樣的範圍、篩選與排序）交給匯出模組。

use jiff::civil::Date;
use jiff::tz::TimeZone;
use what_core::Granularity;
use what_query::{AnalysisQuery, AnalysisResult, RangePreset};

use super::{State, with_state};
use crate::ctx::Ctx;
use crate::export::{file, table::Table, to_csv, views};

/// 有表格可以匯出的頁面。
#[derive(Debug, Clone, Copy)]
pub enum Slot {
    Report,
    Projects,
    Sessions,
    Blocks,
}

impl Slot {
    pub const COUNT: usize = 4;

    pub fn of(query: &AnalysisQuery) -> Option<Self> {
        match query {
            AnalysisQuery::Overview { .. } => None,
            AnalysisQuery::Periods { .. } | AnalysisQuery::Hours { .. } => Some(Slot::Report),
            AnalysisQuery::Projects { .. } => Some(Slot::Projects),
            AnalysisQuery::Sessions { .. } => Some(Slot::Sessions),
            AnalysisQuery::Blocks { .. } => Some(Slot::Blocks),
        }
    }

    /// 畫面目前的排序。
    fn order(self, s: &State) -> Vec<usize> {
        match self {
            Slot::Report => &s.report,
            Slot::Projects => &s.projects,
            Slot::Sessions => &s.sessions,
            Slot::Blocks => &s.blocks,
        }
        .order()
    }
}

/// 一次查詢的條件與結果。
pub struct Loaded {
    query: AnalysisQuery,
    result: AnalysisResult,
    tz: TimeZone,
}

impl Loaded {
    pub fn new(query: AnalysisQuery, result: AnalysisResult, timezone: &str) -> Self {
        Self {
            query,
            result,
            tz: TimeZone::get(timezone).unwrap_or(TimeZone::UTC),
        }
    }

    fn table(&self) -> Option<Table> {
        Some(match &self.result {
            AnalysisResult::Overview { .. } => return None,
            AnalysisResult::Periods { report } => views::periods(report),
            AnalysisResult::Hours { report } => views::hours(&report.rows),
            AnalysisResult::Projects {
                projects,
                session_counts,
            } => views::projects(projects, session_counts, &self.tz),
            AnalysisResult::Sessions { sessions, .. } => views::sessions(sessions, &self.tz),
            AnalysisResult::Blocks { report } => {
                views::blocks(report.blocks.iter().map(|b| (report.source, b)), &self.tz)
            }
        })
    }

    /// 檔名：內容與實際的起訖日期。
    fn name(&self) -> String {
        let today = jiff::Timestamp::now().to_zoned(self.tz.clone()).date();
        let (what, range) = match &self.query {
            AnalysisQuery::Overview { .. } => ("overview".into(), RangePreset::All),
            AnalysisQuery::Hours { range } => ("hourly".into(), *range),
            AnalysisQuery::Periods { granularity, range } => {
                let g = match granularity {
                    Granularity::Daily => "daily",
                    Granularity::Weekly => "weekly",
                    Granularity::Monthly => "monthly",
                };
                (g.into(), *range)
            }
            AnalysisQuery::Projects { range } => ("projects".into(), *range),
            AnalysisQuery::Sessions { range } => ("sessions".into(), *range),
            AnalysisQuery::Blocks { source } => (
                format!("blocks-{}", source.id()),
                RangePreset::LastDays(what_query::BLOCK_HISTORY_DAYS as u32 + 1),
            ),
        };
        format!("whatplus-{what}-{}.csv", range_name(range, today))
    }
}

/// 檔名中的範圍，例如 `2026-01-01_2026-12-31`；沒有起點時是 `all_<結束日>`。
pub fn range_name(range: RangePreset, today: Date) -> String {
    let (since, until) = range.bounds(today);
    let since = since.map_or("all".into(), |d| d.to_string());
    format!("{since}_{}", until.unwrap_or(today))
}

pub fn csv(ctx: &Ctx, slot: Slot) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let ready = with_state(|s| {
        let loaded = s.loaded[slot as usize].as_ref()?;
        let mut table = loaded.table()?;
        table.reorder(&slot.order(s));
        Some((loaded.name(), table))
    });
    let Some((name, table)) = ready.filter(|(_, t)| !t.rows.is_empty()) else {
        ctx.error(ctx.t("Nothing to export yet.", "目前沒有資料可以匯出。"));
        return;
    };
    let Some(path) = file::ask(&ui, &name, "CSV", "csv") else {
        return;
    };
    file::report(ctx, &path, std::fs::write(&path, to_csv(&table)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn file_names_show_the_real_dates() {
        let today = date(2026, 12, 31);
        assert_eq!(
            range_name(RangePreset::LastMonth, today),
            "2026-11-01_2026-11-30"
        );
        assert_eq!(range_name(RangePreset::All, today), "all_2026-12-31");
    }
}
