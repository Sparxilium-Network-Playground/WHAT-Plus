//! 用量分析：伺服器依查詢條件計算，客戶端只負責顯示。
//!
//! 結果型別可序列化，經由協定傳給客戶端。

pub mod detail;
pub mod range;
pub mod views;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use what_core::{Granularity, GroupSummary, Source, UsageRecord, blocks::DEFAULT_BLOCK_HOURS};

pub use detail::{ChoiceRow, DetailRow};
pub use range::{QueryContext, RangePreset};
pub use views::{BlockView, BlocksReport, HourPeriod, HourlyReport, Overview, PeriodReport};

/// Session 列表最多回傳的筆數（最近活動的在前），避免回應過大。
pub const MAX_SESSIONS: usize = 5000;
/// 計費區塊頁最多列出的區塊數。
pub const MAX_BLOCKS: usize = 500;
/// 計費區塊只看最近這麼多天（「歷史最大區塊」上限也以此為準）。
pub const BLOCK_HISTORY_DAYS: i64 = 180;

/// 要計算哪一頁。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "page", rename_all = "snake_case")]
pub enum AnalysisQuery {
    Overview {
        /// 舊版客戶端只送天數；`range` 有值時以它為準。
        range_days: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range: Option<RangePreset>,
    },
    Periods {
        granularity: Granularity,
        range: RangePreset,
    },
    /// 每小時報表（2026-12-06 加入），最長 [`MAX_HOURLY_DAYS`] 天。
    Hours {
        range: RangePreset,
    },
    Projects {
        range: RangePreset,
    },
    Sessions {
        range: RangePreset,
    },
    Blocks {
        source: Source,
    },
}

/// 總覽最長可以看幾天（每日圖每天一根長條）。
pub const MAX_OVERVIEW_DAYS: i64 = 366;

/// 每小時報表最長可以看幾天。
pub const MAX_HOURLY_DAYS: i64 = 31;

/// 總覽實際使用的範圍。
pub fn overview_range(range_days: u32, range: Option<RangePreset>) -> RangePreset {
    range.unwrap_or(RangePreset::LastDays(range_days.clamp(1, MAX_OVERVIEW_DAYS as u32)))
}

/// 篩選條件；空的清單代表全部。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AnalysisFilter {
    #[serde(default)]
    pub sources: Vec<Source>,
    /// 來源機器名稱。
    #[serde(default)]
    pub machines: Vec<String>,
    /// 模型與專案名稱（2026-12-31 加入，匯出頁使用）；舊版伺服器會忽略。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<String>,
}

impl AnalysisFilter {
    /// 最多可以指定的機器數與名稱長度。
    pub const MAX_MACHINES: usize = 200;
    pub const MAX_NAME_CHARS: usize = 200;
    /// 模型或專案的數量與名稱長度（專案名稱可能是路徑）。
    pub const MAX_NAMES: usize = 5000;
    pub const MAX_PROJECT_CHARS: usize = 1000;

    pub fn validate(&self) -> Result<(), String> {
        if self.machines.len() > Self::MAX_MACHINES
            || self
                .machines
                .iter()
                .any(|m| m.chars().count() > Self::MAX_NAME_CHARS)
        {
            return Err("too many machines or machine name too long".into());
        }
        if [&self.models, &self.projects].iter().any(|names| {
            names.len() > Self::MAX_NAMES
                || names
                    .iter()
                    .any(|n| n.chars().count() > Self::MAX_PROJECT_CHARS)
        }) {
            return Err("too many models or projects, or a name is too long".into());
        }
        Ok(())
    }

    /// 沒有任何限制。
    pub fn is_all(&self) -> bool {
        self.sources.is_empty()
            && self.machines.is_empty()
            && self.models.is_empty()
            && self.projects.is_empty()
    }

    pub fn has_machine(&self, name: &str) -> bool {
        self.machines.is_empty() || self.machines.iter().any(|m| m == name)
    }

    /// 紀錄符合模型與專案的條件。
    pub fn has_record(&self, record: &UsageRecord) -> bool {
        (self.models.is_empty() || self.models.contains(&record.model))
            && (self.projects.is_empty() || self.projects.contains(&record.project))
    }

    pub fn has_source(&self, source: Source) -> bool {
        self.sources.is_empty() || self.sources.contains(&source)
    }
}

/// 進行中的計費區塊（總覽頁的卡片）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveBlock {
    pub source: Source,
    pub view: BlockView,
    pub token_limit: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "page", rename_all = "snake_case")]
pub enum AnalysisResult {
    Overview {
        overview: Box<Overview>,
        active: Option<ActiveBlock>,
    },
    Periods {
        report: PeriodReport,
    },
    Hours {
        report: HourlyReport,
    },
    Projects {
        projects: Vec<GroupSummary>,
        /// 與 `projects` 同順序，各專案的 Session 數。
        session_counts: Vec<u64>,
    },
    Sessions {
        sessions: Vec<GroupSummary>,
        /// 截斷前的總數。
        total: u64,
    },
    Blocks {
        report: BlocksReport,
    },
}

/// 計算這個查詢需要的最早紀錄時間；`None` 代表全部。
pub fn needed_since(query: &AnalysisQuery, ctx: &QueryContext) -> Option<Timestamp> {
    let today = ctx.today();
    let history = today
        .checked_sub(jiff::Span::new().days(BLOCK_HISTORY_DAYS))
        .ok();
    let date = match query {
        AnalysisQuery::Overview { range_days, range } => {
            let range = overview_range(*range_days, *range).bounds(today).0;
            [
                range,
                Some(ctx.week_start_date()),
                Some(today.first_of_month()),
                history,
            ]
            .into_iter()
            .flatten()
            .min()
        }
        AnalysisQuery::Periods { range, .. }
        | AnalysisQuery::Hours { range }
        | AnalysisQuery::Projects { range }
        | AnalysisQuery::Sessions { range } => range.bounds(today).0,
        AnalysisQuery::Blocks { .. } => history,
    }?;
    Some(ctx.start_of(date))
}

/// 依查詢計算結果。`records` 應已依機器篩選；來源篩選在這裡套用。
pub fn run(
    records: &[UsageRecord],
    filter: &AnalysisFilter,
    ctx: &QueryContext,
    query: &AnalysisQuery,
) -> AnalysisResult {
    let sources = &filter.sources;
    match query {
        AnalysisQuery::Overview { range_days, range } => {
            let overview = views::overview(records, sources, ctx, overview_range(*range_days, *range));
            // 依 Claude Code、Codex、Antigravity 的順序取第一個進行中的區塊。
            let active = Source::ALL
                .iter()
                .filter(|s| sources.is_empty() || sources.contains(s))
                .find_map(|source| {
                    let r = views::blocks_report(records, *source, ctx, DEFAULT_BLOCK_HOURS, 1);
                    r.active.map(|view| ActiveBlock {
                        source: *source,
                        view,
                        token_limit: r.token_limit,
                    })
                });
            AnalysisResult::Overview {
                overview: Box::new(overview),
                active,
            }
        }
        AnalysisQuery::Periods { granularity, range } => AnalysisResult::Periods {
            report: views::period_report(records, sources, ctx, *granularity, *range),
        },
        AnalysisQuery::Hours { range } => AnalysisResult::Hours {
            report: views::hourly_report(records, sources, ctx, *range),
        },
        AnalysisQuery::Projects { range } => {
            let projects = views::projects(records, sources, ctx, *range);
            let sessions = views::sessions(records, sources, ctx, *range);
            let mut counts = std::collections::HashMap::<&str, u64>::new();
            for s in &sessions {
                *counts.entry(s.project.as_str()).or_default() += 1;
            }
            let session_counts = projects
                .iter()
                .map(|p| counts.get(p.key.as_str()).copied().unwrap_or(0))
                .collect();
            AnalysisResult::Projects {
                projects,
                session_counts,
            }
        }
        AnalysisQuery::Sessions { range } => {
            let mut sessions = views::sessions(records, sources, ctx, *range);
            let total = sessions.len() as u64;
            sessions.truncate(MAX_SESSIONS);
            AnalysisResult::Sessions { sessions, total }
        }
        AnalysisQuery::Blocks { source } => AnalysisResult::Blocks {
            report: views::blocks_report(records, *source, ctx, DEFAULT_BLOCK_HOURS, MAX_BLOCKS),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::Weekday;
    use jiff::tz::TimeZone;
    use what_core::test_support::record;

    fn ctx() -> QueryContext {
        QueryContext {
            tz: TimeZone::UTC,
            week_start: Weekday::Monday,
            now: "2026-11-12T12:00:00Z".parse().unwrap(),
        }
    }

    #[test]
    fn runs_each_page_and_round_trips_as_json() {
        let records = vec![
            record(Source::ClaudeCode, "2026-11-12T10:00:00Z", "a", 1.0),
            record(Source::Codex, "2026-11-11T10:00:00Z", "b", 2.0),
        ];
        let queries = [
            AnalysisQuery::Overview {
                range_days: 30,
                range: None,
            },
            AnalysisQuery::Overview {
                range_days: 30,
                range: Some(RangePreset::LastMonth),
            },
            AnalysisQuery::Periods {
                granularity: Granularity::Weekly,
                range: RangePreset::All,
            },
            AnalysisQuery::Projects {
                range: RangePreset::LastDays(7),
            },
            AnalysisQuery::Sessions {
                range: RangePreset::ThisMonth,
            },
            AnalysisQuery::Blocks {
                source: Source::ClaudeCode,
            },
            AnalysisQuery::Hours {
                range: RangePreset::LastDays(3),
            },
        ];
        for q in &queries {
            let out = run(&records, &AnalysisFilter::default(), &ctx(), q);
            let json = serde_json::to_string(&out).unwrap();
            let back: AnalysisResult = serde_json::from_str(&json).unwrap();
            assert_eq!(back, out);
            let q_json = serde_json::to_string(q).unwrap();
            assert_eq!(&serde_json::from_str::<AnalysisQuery>(&q_json).unwrap(), q);
        }
        let AnalysisResult::Projects { session_counts, .. } = run(
            &records,
            &AnalysisFilter::default(),
            &ctx(),
            &queries[3],
        ) else {
            panic!()
        };
        assert_eq!(session_counts, vec![2], "兩個來源各一個 Session");
        let AnalysisResult::Overview { active, .. } = run(
            &records,
            &AnalysisFilter {
                sources: vec![Source::ClaudeCode],
                ..Default::default()
            },
            &ctx(),
            &queries[0],
        ) else {
            panic!()
        };
        assert_eq!(active.unwrap().source, Source::ClaudeCode);
    }

    #[test]
    fn needed_since_covers_month_and_week() {
        let c = ctx();
        let since = needed_since(
            &AnalysisQuery::Overview {
                range_days: 7,
                range: None,
            },
            &c,
        ).unwrap();
        assert!(since <= "2026-11-01T00:00:00Z".parse().unwrap());
        assert_eq!(
            needed_since(
                &AnalysisQuery::Projects {
                    range: RangePreset::All
                },
                &c
            ),
            None
        );
    }
}
