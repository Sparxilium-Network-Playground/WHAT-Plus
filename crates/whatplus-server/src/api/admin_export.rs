//! 管理客戶端：匯出用的明細與篩選選項（唯讀）。

use what_query::{AnalysisFilter, DetailRow, QueryContext, RangePreset, detail};
use whatplus_proto::Response;

use super::admin_analysis::{context, records_since, validate_range};
use super::{ApiError, ApiResult};
use crate::app::App;

pub fn detail(app: &App, range: RangePreset, filter: AnalysisFilter, offset: u64) -> ApiResult {
    let ctx = context(app);
    let rows = rows(app, &ctx, range, &filter)?;
    let total = rows.len() as u64;
    Ok(Response::ExportDetail {
        rows: detail::page(rows, usize::try_from(offset).unwrap_or(usize::MAX)),
        total,
        timezone: app.settings.timezone_name.clone(),
        today: ctx.today(),
    })
}

pub fn choices(app: &App, range: RangePreset) -> ApiResult {
    let rows = rows(app, &context(app), range, &AnalysisFilter::default())?;
    let (rows, total) = detail::choices(&rows);
    Ok(Response::ExportChoices {
        rows,
        total: total as u64,
    })
}

fn rows(
    app: &App,
    ctx: &QueryContext,
    range: RangePreset,
    filter: &AnalysisFilter,
) -> Result<Vec<DetailRow>, ApiError> {
    filter.validate().map_err(ApiError::User)?;
    validate_range(range)?;
    let since = range.bounds(ctx.today()).0.map(|d| ctx.start_of(d));
    let records = records_since(app, ctx, since, filter)?;
    Ok(detail::detail(
        records.iter().map(|r| (r.agent_name.as_str(), &r.record)),
        &filter.sources,
        ctx,
        range,
    ))
}
