//! 管理客戶端：用量分析（總覽、期間報表、每小時報表、專案、Session、計費區塊）。

use jiff::Timestamp;
use jiff::civil::Weekday;
use what_query::{AnalysisFilter, AnalysisQuery, QueryContext, RangePreset};
use whatplus_proto::{Response, Role};

use super::{ApiError, ApiResult};
use crate::app::App;
use crate::db::StoredRecord;

/// 範圍的天數或月數上限。
const MAX_RANGE_COUNT: u32 = 3660;

pub fn analyze(app: &App, query: AnalysisQuery, filter: AnalysisFilter) -> ApiResult {
    validate(&query, &filter)?;
    let ctx = context(app);
    let since = what_query::needed_since(&query, &ctx);
    let records: Vec<_> = records_since(app, &ctx, since, &filter)?
        .into_iter()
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

pub fn context(app: &App) -> QueryContext {
    QueryContext {
        tz: app.settings.timezone.clone(),
        week_start: Weekday::Monday,
        now: Timestamp::now(),
    }
}

/// `since` 之後、符合機器、模型與專案篩選的紀錄；`None` 代表全部。
pub fn records_since(
    app: &App,
    ctx: &QueryContext,
    since: Option<Timestamp>,
    filter: &AnalysisFilter,
) -> anyhow::Result<Vec<StoredRecord>> {
    // 上限取遠一點：來源端的時鐘可能稍快。
    let until = ctx
        .now
        .checked_add(jiff::SignedDuration::from_hours(24 * 366))
        .unwrap_or(ctx.now);
    let mut records = app
        .store
        .records_between(since.unwrap_or(Timestamp::UNIX_EPOCH), until)?;
    records.retain(|r| filter.has_machine(&r.agent_name) && filter.has_record(&r.record));
    Ok(records)
}

fn validate(query: &AnalysisQuery, filter: &AnalysisFilter) -> Result<(), ApiError> {
    let bad = |m: &str| Err(ApiError::User(m.to_string()));
    filter.validate().map_err(ApiError::User)?;
    let range = match query {
        AnalysisQuery::Overview {
            range_days,
            range: None,
        } => Some(RangePreset::LastDays(*range_days)),
        AnalysisQuery::Overview {
            range: Some(range), ..
        } => {
            // 總覽每天一根長條，範圍要有起點且不能太長。
            let days = range.days(jiff::Zoned::now().date());
            if !matches!(days, Some(1..=what_query::MAX_OVERVIEW_DAYS)) {
                return bad("overview range must be between 1 and 366 days");
            }
            Some(*range)
        }
        AnalysisQuery::Hours { range } => {
            // 每天 24 根長條，範圍要有起點且不能太長。
            let days = range.days(jiff::Zoned::now().date());
            if !matches!(days, Some(1..=what_query::MAX_HOURLY_DAYS)) {
                return bad("hourly range must be between 1 and 31 days");
            }
            Some(*range)
        }
        AnalysisQuery::Periods { range, .. }
        | AnalysisQuery::Projects { range }
        | AnalysisQuery::Sessions { range } => Some(*range),
        AnalysisQuery::Blocks { .. } => None,
    };
    range.map_or(Ok(()), validate_range)
}

pub fn validate_range(range: RangePreset) -> Result<(), ApiError> {
    let bad = |m: &str| Err(ApiError::User(m.to_string()));
    match range {
        RangePreset::LastDays(n) | RangePreset::LastMonths(n)
            if n == 0 || n > MAX_RANGE_COUNT =>
        {
            bad("range must be between 1 and 3660")
        }
        RangePreset::Between { since, until }
            if since > until || (until - since).get_days() >= MAX_RANGE_COUNT as i32 =>
        {
            bad("date range must start before it ends and span at most 3660 days")
        }
        _ => Ok(()),
    }
}
