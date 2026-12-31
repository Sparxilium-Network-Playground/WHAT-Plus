//! 匯出用的明細：每天 × 機器 × 工具 × 專案 × 模型一列。其他彙總表都可以由這些列加總出來。

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use what_core::{Source, UsageRecord, UsageTotals, report};

use crate::{QueryContext, RangePreset};

/// 一次回應最多的列數與約略大小（遠小於協定的封包上限）；更多的用 `offset` 分次取。
const PAGE_ROWS: usize = 10_000;
const PAGE_BYTES: usize = 8 * 1024 * 1024;
/// 一列除了名稱以外的 JSON 大約大小。
const ROW_BYTES: usize = 320;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailRow {
    /// 伺服器時區的日期。
    pub date: Date,
    pub machine: String,
    pub source: Source,
    pub project: String,
    pub model: String,
    pub totals: UsageTotals,
    /// 有紀錄在價格表找不到模型，費用可能低估。
    pub pricing_missing: bool,
}

/// 範圍內的所有列，順序固定（日期、機器、工具、專案、模型）。`records` 是（機器名稱, 紀錄）。
pub fn detail<'a>(
    records: impl IntoIterator<Item = (&'a str, &'a UsageRecord)>,
    sources: &[Source],
    ctx: &QueryContext,
    range: RangePreset,
) -> Vec<DetailRow> {
    let (since, until) = range.bounds(ctx.today());
    let mut rows = BTreeMap::<(Date, &str, Source, &str, &str), (UsageTotals, bool)>::new();
    for (machine, r) in records {
        if !sources.is_empty() && !sources.contains(&r.source) {
            continue;
        }
        let date = report::local_date(r.timestamp, &ctx.tz);
        if since.is_some_and(|s| date < s) || until.is_some_and(|u| date > u) {
            continue;
        }
        let row = rows
            .entry((date, machine, r.source, &r.project, &r.model))
            .or_default();
        row.0.add_record(r);
        row.1 |= r.pricing_missing;
    }
    rows.into_iter()
        .map(
            |((date, machine, source, project, model), (totals, pricing_missing))| DetailRow {
                date,
                machine: machine.into(),
                source,
                project: project.into(),
                model: model.into(),
                totals,
                pricing_missing,
            },
        )
        .collect()
}

/// 從 `offset` 開始、放得進一次回應的列；還有資料時至少回傳一列。
pub fn page(rows: Vec<DetailRow>, offset: usize) -> Vec<DetailRow> {
    let mut bytes = 0;
    rows.into_iter()
        .skip(offset)
        .take(PAGE_ROWS)
        .take_while(|r| {
            let first = bytes == 0;
            // JSON 跳脫後最長是原本的 6 倍。
            bytes += ROW_BYTES + 6 * (r.machine.len() + r.project.len() + r.model.len());
            first || bytes <= PAGE_BYTES
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::{Weekday, date};
    use jiff::tz::TimeZone;
    use what_core::test_support::record;

    #[test]
    fn groups_by_local_day_and_machine_and_pages() {
        let ctx = QueryContext {
            tz: TimeZone::fixed(jiff::tz::offset(8)),
            week_start: Weekday::Monday,
            now: "2026-11-12T12:00:00Z".parse().unwrap(),
        };
        let a = record(Source::ClaudeCode, "2026-11-11T15:00:00Z", "s", 1.0);
        // UTC 的 11/11 在 +8 是 11/12。
        let b = record(Source::ClaudeCode, "2026-11-11T17:00:00Z", "s", 2.0);
        let c = record(Source::Codex, "2026-11-12T01:00:00Z", "s", 4.0);
        let old = record(Source::Codex, "2026-10-01T01:00:00Z", "s", 8.0);
        let all = [
            ("pc", &a),
            ("pc", &b),
            ("nas", &b),
            ("pc", &c),
            ("pc", &c),
            ("pc", &old),
        ];
        let rows = detail(all, &[], &ctx, RangePreset::ThisMonth);
        let brief: Vec<_> = rows
            .iter()
            .map(|r| {
                (
                    r.date.day(),
                    r.machine.as_str(),
                    r.source,
                    r.totals.cost_usd,
                )
            })
            .collect();
        assert_eq!(
            brief,
            [
                (11, "pc", Source::ClaudeCode, 1.0),
                (12, "nas", Source::ClaudeCode, 2.0),
                (12, "pc", Source::ClaudeCode, 2.0),
                (12, "pc", Source::Codex, 8.0),
            ]
        );
        assert_eq!(rows[0].date, date(2026, 11, 11));
        assert_eq!(
            detail(all, &[Source::Codex], &ctx, RangePreset::All).len(),
            2
        );
        assert_eq!(page(rows.clone(), 3).len(), 1);
        assert!(page(rows.clone(), 4).is_empty());

        // 名稱很長時一次少回一點，但一定有進度。
        let mut long = rows;
        for r in &mut long {
            r.project = "x".repeat(PAGE_BYTES);
        }
        assert_eq!(page(long, 0).len(), 1);
    }
}
