//! 今日用量列：每次載入分析頁時另外查詢今天的用量。
//!
//! 用「最近 1 天」的總覽查詢，舊版伺服器也看得懂；範圍內的模型與來源即為今天的拆分。

use what_core::{Source, UsageTotals};
use what_query::{AnalysisQuery, Overview};

use super::common::Vc;
use super::format;
use crate::TodayUsage;

pub fn query() -> AnalysisQuery {
    AnalysisQuery::Overview {
        range_days: 1,
        range: None,
    }
}

pub fn to_ui(out: &Overview, vc: &Vc) -> TodayUsage {
    let t: &UsageTotals = &out.today;
    let used = t.requests > 0;
    let source_cost = |source: Source| {
        out.per_source
            .iter()
            .find(|(s, totals)| *s == source && totals.requests > 0)
            .map(|(_, totals)| format::usd(totals.cost_usd))
            .unwrap_or_default()
    };
    let top_model = out
        .models
        .first()
        .filter(|_| used)
        .map(|m| {
            let cost = format::usd(m.totals.cost_usd);
            vc.t(
                &format!("Top model {} {cost}", m.model),
                &format!("主要模型 {} {cost}", m.model),
            )
        })
        .unwrap_or_default();
    let (input, output) = (
        format::tokens(t.tokens.input),
        format::tokens(t.tokens.output),
    );
    let total = format::tokens(t.tokens.total());
    let requests = format::int(t.requests);
    TodayUsage {
        present: true,
        cost: format::usd(t.cost_usd).into(),
        tokens: if used {
            vc.t(
                &format!("{total} tokens (input {input} · output {output})"),
                &format!("{total} tokens（輸入 {input} · 輸出 {output}）"),
            )
        } else {
            String::new()
        }
        .into(),
        requests: if used {
            vc.t(
                &format!("{requests} requests"),
                &format!("{requests} 次請求"),
            )
        } else {
            String::new()
        }
        .into(),
        claude: source_cost(Source::ClaudeCode).into(),
        codex: source_cost(Source::Codex).into(),
        antigravity: source_cost(Source::Antigravity).into(),
        top_model: top_model.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use what_core::{ModelUsage, TokenCounts};

    fn vc() -> Vc {
        Vc {
            zh: true,
            tz: jiff::tz::TimeZone::UTC,
            now: jiff::Timestamp::UNIX_EPOCH,
        }
    }

    fn totals(cost: f64, requests: u64) -> UsageTotals {
        UsageTotals {
            tokens: TokenCounts {
                input: 1_000,
                output: 500,
                ..Default::default()
            },
            cost_usd: cost,
            requests,
        }
    }

    fn overview(today: UsageTotals, per_source: Vec<(Source, UsageTotals)>) -> Overview {
        Overview {
            today,
            this_week: today,
            this_month: today,
            range: today,
            daily_series: vec![],
            models: if today.requests > 0 {
                vec![ModelUsage {
                    source: Source::ClaudeCode,
                    model: "claude-opus".into(),
                    totals: today,
                }]
            } else {
                vec![]
            },
            per_source,
        }
    }

    #[test]
    fn shows_totals_sources_and_top_model() {
        let out = overview(
            totals(2.5, 3),
            vec![
                (Source::ClaudeCode, totals(2.5, 3)),
                (Source::Codex, UsageTotals::default()),
            ],
        );
        let ui = to_ui(&out, &vc());
        assert!(ui.present);
        assert_eq!(ui.cost, "$2.50");
        assert_eq!(ui.requests, "3 次請求");
        assert_eq!(ui.claude, "$2.50");
        assert_eq!(ui.codex, "");
        assert_eq!(ui.top_model, "主要模型 claude-opus $2.50");
    }

    #[test]
    fn no_usage_leaves_details_empty() {
        let ui = to_ui(&overview(UsageTotals::default(), vec![]), &vc());
        assert!(ui.present);
        assert_eq!(ui.requests, "");
        assert_eq!(ui.tokens, "");
        assert_eq!(ui.top_model, "");
    }
}
