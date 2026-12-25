//! 管理客戶端：狀態、Discord 目的地、排程、手動推送。

use whatplus_proto::{
    Destination, EmbedPreview, Language, ManualRange, ReportContent, Response, Schedule,
    ServerStatus, WebSocketStatus,
};

use super::{ApiError, ApiResult};
use crate::app::App;
use crate::db::runtime;
use crate::delivery::{pick_destinations, send_report};
use crate::report::{self, card::Card, period::manual_period};
use crate::validate;

pub fn status(app: &App) -> ApiResult {
    let store = &app.store;
    let agents = store
        .list_keys()?
        .iter()
        .filter(|k| k.role == whatplus_proto::Role::Agent)
        .count() as u64;
    Ok(Response::Status {
        status: ServerStatus {
            server_version: env!("CARGO_PKG_VERSION").to_string(),
            timezone: app.settings.timezone_name.clone(),
            host_fingerprint: app.host_fingerprint.clone(),
            discord: store
                .runtime_get(runtime::DISCORD_STATUS)?
                .unwrap_or_else(|| "unknown".into()),
            agents,
            records: store.record_count()?,
            allowed_cidrs: store.allowed_networks()?,
            last_report_at: store.runtime_get(runtime::LAST_REPORT_AT)?,
            last_report_result: store.runtime_get(runtime::LAST_REPORT_RESULT)?,
            websocket: Some(WebSocketStatus {
                port: app.settings.ws_port,
                trusted_proxies: app.settings.ws_trusted_text.clone(),
            }),
        },
    })
}

pub async fn guilds(app: &App) -> ApiResult {
    let guilds = app
        .discord
        .guilds()
        .await
        .map_err(|e| ApiError::User(format!("{e:#}")))?;
    Ok(Response::Guilds { guilds })
}

pub fn destinations(app: &App) -> ApiResult {
    Ok(Response::Destinations {
        destinations: app.store.list_destinations()?,
    })
}

pub fn save_destination(app: &App, d: &Destination) -> ApiResult {
    let d = validate::destination(d)?;
    let id = app.store.save_destination(&d)?;
    Ok(Response::Saved { id })
}

pub fn delete_destination(app: &App, id: i64) -> ApiResult {
    let in_use = app
        .store
        .list_schedules()?
        .into_iter()
        .find(|s| s.destination_ids.contains(&id));
    if let Some(s) = in_use {
        return Err(ApiError::User(format!(
            "destination is used by schedule \"{}\"; remove it there first",
            s.name
        )));
    }
    app.store.delete_destination(id)?;
    Ok(Response::Ok)
}

pub async fn test_destination(app: &App, id: i64) -> ApiResult {
    let dest = app
        .store
        .destination(id)?
        .ok_or_else(|| ApiError::User("destination not found".into()))?;
    let card = crate::report::format::test_card(&dest.name, dest.language);
    let result = app
        .discord
        .deliver(&dest, std::slice::from_ref(&card))
        .await;
    Ok(Response::Sent {
        results: vec![result],
    })
}

pub fn schedules(app: &App) -> ApiResult {
    Ok(Response::Schedules {
        schedules: app.store.list_schedules()?,
    })
}

pub fn save_schedule(app: &App, s: &Schedule) -> ApiResult {
    let known: Vec<i64> = app
        .store
        .list_destinations()?
        .iter()
        .map(|d| d.id)
        .collect();
    let s = validate::schedule(s, &known)?;
    let id = app.store.save_schedule(&s)?;
    Ok(Response::Saved { id })
}

pub fn delete_schedule(app: &App, id: i64) -> ApiResult {
    app.store.delete_schedule(id)?;
    Ok(Response::Ok)
}

fn preview_response(cards: &[Card]) -> Response {
    let text: Vec<String> = cards.iter().map(Card::to_text).collect();
    let embeds: Vec<EmbedPreview> = cards.iter().map(Into::into).collect();
    Response::Preview {
        text: text.join("\n\n"),
        embed: embeds.first().cloned(),
        embeds,
    }
}

pub fn preview(app: &App, range: ManualRange, content: ReportContent, lang: Language) -> ApiResult {
    content.validate().map_err(ApiError::User)?;
    range.validate().map_err(ApiError::User)?;
    let period = manual_period(range, &app.now())?;
    let cards = report::build(app, &period, &content, lang)?;
    Ok(preview_response(&cards))
}

/// `language` 為 `Some` 時所有頻道都用該語言，否則各頻道用自己設定的語言。
pub async fn send(
    app: &App,
    range: ManualRange,
    content: ReportContent,
    ids: &[i64],
    language: Option<Language>,
) -> ApiResult {
    content.validate().map_err(ApiError::User)?;
    if ids.is_empty() {
        return Err(ApiError::User("select at least one destination".into()));
    }
    let destinations = pick_destinations(app, ids)?;
    range.validate().map_err(ApiError::User)?;
    let period = manual_period(range, &app.now())?;
    let results = send_report(app, &period, &content, &destinations, language).await?;
    Ok(Response::Sent { results })
}

/// 排程最近一期的期間（排程上次應該觸發時所報告的期間）。
fn schedule_period(app: &App, s: &Schedule) -> Result<crate::report::period::Period, ApiError> {
    let due = crate::report::period::latest_due(s.kind, &app.now())?;
    Ok(crate::report::period::scheduled_period(s.kind, &due)?)
}

fn known_destinations(app: &App) -> Result<Vec<i64>, ApiError> {
    Ok(app
        .store
        .list_destinations()?
        .iter()
        .map(|d| d.id)
        .collect())
}

/// 預覽不需要選頻道，只檢查週期與內容。
pub fn preview_schedule(app: &App, s: &Schedule, lang: Language) -> ApiResult {
    s.kind.validate().map_err(ApiError::User)?;
    s.content.validate().map_err(ApiError::User)?;
    let period = schedule_period(app, s)?;
    let cards = report::build(app, &period, &s.content, lang)?;
    Ok(preview_response(&cards))
}

/// 立即發送排程最近一期的報告；各頻道用自己的語言，不更新排程的執行紀錄。
pub async fn run_schedule(app: &App, s: &Schedule) -> ApiResult {
    let s = validate::schedule(s, &known_destinations(app)?)?;
    let period = schedule_period(app, &s)?;
    let destinations = pick_destinations(app, &s.destination_ids)?;
    let results = send_report(app, &period, &s.content, &destinations, None).await?;
    Ok(Response::Sent { results })
}
