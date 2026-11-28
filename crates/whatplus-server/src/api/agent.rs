//! 來源端請求：上傳紀錄。費用由伺服器以目前的價格表計算。

use what_core::UsageRecord;
use whatplus_proto::{MAX_UPLOAD_BATCH, Response};

use super::{ApiError, ApiResult};
use crate::app::App;
use crate::auth::Identity;

pub fn upload(app: &App, who: &Identity, mut records: Vec<UsageRecord>) -> ApiResult {
    if records.len() > MAX_UPLOAD_BATCH {
        return Err(ApiError::User(format!(
            "batch too large ({} > {MAX_UPLOAD_BATCH})",
            records.len()
        )));
    }
    app.pricing.price_records(&mut records);
    let accepted = app.store.upsert_records(who.key_id, &records)?;
    tracing::info!(agent = %who.name, accepted, "records uploaded");
    Ok(Response::Uploaded { accepted })
}

pub fn upload_state(app: &App, who: &Identity) -> ApiResult {
    let state = app.store.upload_state(who.key_id)?;
    Ok(Response::UploadState {
        latest: state.latest,
        records: state.records,
        latest_priced: state.latest_priced,
    })
}
