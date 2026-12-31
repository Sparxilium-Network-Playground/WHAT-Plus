//! 管理客戶端：匯出用的明細（唯讀）。

use what_query::{AnalysisFilter, RangePreset, detail};
use whatplus_proto::Response;

use super::admin_analysis::{context, records_since, validate_range};
use super::{ApiError, ApiResult};
use crate::app::App;

pub fn detail(app: &App, range: RangePreset, filter: AnalysisFilter, offset: u64) -> ApiResult {
    filter.validate().map_err(ApiError::User)?;
    validate_range(range)?;
    let ctx = context(app);
    let since = range.bounds(ctx.today()).0.map(|d| ctx.start_of(d));
    let records = records_since(app, &ctx, since, &filter)?;
    let rows = detail::detail(
        records.iter().map(|r| (r.agent_name.as_str(), &r.record)),
        &filter.sources,
        &ctx,
        range,
    );
    let total = rows.len() as u64;
    Ok(Response::ExportDetail {
        rows: detail::page(rows, usize::try_from(offset).unwrap_or(usize::MAX)),
        total,
        timezone: app.settings.timezone_name.clone(),
        today: ctx.today(),
    })
}
