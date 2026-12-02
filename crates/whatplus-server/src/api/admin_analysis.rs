//! 管理客戶端：用量分析（總覽、期間報表、專案、Session、計費區塊）。

use jiff::Timestamp;
use jiff::civil::Weekday;
use what_query::{AnalysisFilter, AnalysisQuery, QueryContext, RangePreset};
use whatplus_proto::{Response, Role};

use super::{ApiError, ApiResult};
use crate::app::App;

/// 篩選最多可以指定的機器數與名稱長度。
const MAX_MACHINES: usize = 200;
const MAX_NAME_CHARS: usize = 200;
/// 範圍的天數或月數上限。
const MAX_RANGE_COUNT: u32 = 3660;

pub fn analyze(app: &App, query: AnalysisQuery, filter: AnalysisFilter) -> ApiResult {
    validate(&query, &filter)?;
    let ctx = QueryContext {
        tz: app.settings.timezone.clone(),
        week_start: Weekday::Monday,
        now: Timestamp::now(),
    };
    let since = what_query::needed_since(&query, &ctx).unwrap_or(Timestamp::UNIX_EPOCH);
    // 上限取遠一點：來源端的時鐘可能稍快。
    let until = ctx
        .now
        .checked_add(jiff::SignedDuration::from_hours(24 * 366))
        .unwrap_or(ctx.now);
    let records: Vec<_> = app
        .store
        .records_between(since, until)?
        .into_iter()
        .filter(|r| filter.machines.is_empty() || filter.machines.contains(&r.agent_name))
        .map(|r| r.record)
        .collect();
    let result = what_query::run(&records, &filter, &ctx, &query);
    let machines = app
        .store
        .list_keys()?
        .into_iter()
        .filter(|k| k.role == Role::Agent && k.enabled)
        .map(|k| k.name)
        .collect();
    Ok(Response::Analysis {
        result: Box::new(result),
        timezone: app.settings.timezone_name.clone(),
        machines,
    })
}

fn validate(query: &AnalysisQuery, filter: &AnalysisFilter) -> Result<(), ApiError> {
    let bad = |m: &str| Err(ApiError::User(m.to_string()));
    if filter.machines.len() > MAX_MACHINES
        || filter
            .machines
            .iter()
            .any(|m| m.chars().count() > MAX_NAME_CHARS)
    {
        return bad("too many machines or machine name too long");
    }
    let range = match query {
        AnalysisQuery::Overview { range_days } => Some(RangePreset::LastDays(*range_days)),
        AnalysisQuery::Periods { range, .. }
        | AnalysisQuery::Projects { range }
        | AnalysisQuery::Sessions { range } => Some(*range),
        AnalysisQuery::Blocks { .. } => None,
    };
    match range {
        Some(RangePreset::LastDays(n) | RangePreset::LastMonths(n))
            if n == 0 || n > MAX_RANGE_COUNT =>
        {
            bad("range must be between 1 and 3660")
        }
        _ => Ok(()),
    }
}
