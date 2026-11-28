//! 管理客戶端：價格表狀態、自動更新設定、立即更新。

use whatplus_proto::{
    ModelPrice, PRICE_QUERY_MAX_CHARS, PRICE_SEARCH_LIMIT, PricingSettings, PricingSource,
    PricingStatus, Response,
};

use super::{ApiError, ApiResult};
use crate::app::App;
use crate::db::{runtime, settings};
use crate::pricing::auto;

pub fn status(app: &App) -> Result<PricingStatus, ApiError> {
    let store = &app.store;
    let settings: PricingSettings = store.setting(settings::PRICING)?.unwrap_or_default();
    let (source, fetched_at, models) = match app.pricing.table().origin() {
        what_pricing::PricingOrigin::Embedded => (PricingSource::Embedded, None, None),
        what_pricing::PricingOrigin::Updated { fetched_at, models } => (
            PricingSource::Downloaded,
            Some(
                fetched_at
                    .round(jiff::Unit::Second)
                    .unwrap_or(*fetched_at)
                    .to_string(),
            ),
            Some(*models as u64),
        ),
    };
    let (priced_records, legacy_records) = store.pricing_counts()?;
    Ok(PricingStatus {
        settings,
        source,
        fetched_at,
        models,
        last_attempt_at: store.runtime_get(runtime::PRICING_LAST_ATTEMPT_AT)?,
        last_result: store.runtime_get(runtime::PRICING_LAST_RESULT)?,
        next_auto_update_at: auto::next_run(&settings, &app.now())
            .map(|z| z.strftime("%Y-%m-%d %H:%M").to_string()),
        priced_records,
        legacy_records,
        timezone: app.settings.timezone_name.clone(),
    })
}

pub fn get(app: &App) -> ApiResult {
    Ok(Response::Pricing {
        status: status(app)?,
    })
}

pub fn save_settings(app: &App, settings: PricingSettings) -> ApiResult {
    settings.validate()?;
    app.store.set_setting(settings::PRICING, &settings)?;
    tracing::info!(
        auto_update = settings.auto_update,
        "price update settings saved ({:02}:{:02})",
        settings.hour,
        settings.minute
    );
    get(app)
}

pub fn search(app: &App, query: &str) -> ApiResult {
    if query.chars().count() > PRICE_QUERY_MAX_CHARS {
        return Err(ApiError::User(format!(
            "search text is too long (max {PRICE_QUERY_MAX_CHARS} characters)"
        )));
    }
    let found = app.pricing.table().search(query, PRICE_SEARCH_LIMIT);
    Ok(Response::PriceList {
        models: found
            .models
            .into_iter()
            .map(|m| ModelPrice {
                model: m.model,
                input: m.input,
                output: m.output,
                cache_write: m.cache_write,
                cache_read: m.cache_read,
                input_long: m.input_long,
                output_long: m.output_long,
            })
            .collect(),
        total: found.total as u64,
    })
}

pub async fn update_now(app: &App) -> ApiResult {
    match app.pricing.update(&app.store).await {
        Ok(result) => tracing::info!("price update: {result}"),
        // 下載或驗證失敗是預期內的錯誤（網路、網站），回給客戶端看。
        Err(e) => {
            tracing::warn!("price update failed: {e:#}");
            return Err(ApiError::User(format!("price update failed: {e:#}")));
        }
    }
    get(app)
}
