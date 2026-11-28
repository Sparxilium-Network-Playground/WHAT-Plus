//! 每日自動更新價格表。每分鐘檢查一次；設定關閉時不做任何事。
//!
//! - 只在設定的時間之後更新一次，失敗時等到隔天再試（結果會顯示在管理客戶端）。
//! - 設定修改之前的觸發時間不算，避免剛開啟就立刻下載。
//! - 伺服器停機時錯過的更新，開機後補做一次。

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use jiff::{Timestamp, ToSpan, Zoned};
use whatplus_proto::{PricingSettings, ScheduleKind};

use crate::app::App;
use crate::db::{runtime, settings};
use crate::report::period::latest_due;

const TICK: Duration = Duration::from_secs(60);

pub async fn run(app: Arc<App>) {
    let mut ticker = tokio::time::interval(TICK);
    loop {
        ticker.tick().await;
        if let Err(e) = tick(&app).await {
            tracing::warn!("automatic price update: {e:#}");
        }
    }
}

fn daily(s: &PricingSettings) -> ScheduleKind {
    ScheduleKind::Daily {
        hour: s.hour,
        minute: s.minute,
    }
}

/// 這次觸發是否該更新。
pub fn should_run(due: Timestamp, last_due: Option<Timestamp>, saved: Option<Timestamp>) -> bool {
    last_due.is_none_or(|last| last < due) && saved.is_none_or(|saved| saved <= due)
}

/// 下一次自動更新的時間；關閉時為 `None`。
pub fn next_run(s: &PricingSettings, now: &Zoned) -> Option<Zoned> {
    if !s.auto_update {
        return None;
    }
    let latest = latest_due(daily(s), now).ok()?;
    latest.checked_add(1.day()).ok()
}

async fn tick(app: &App) -> Result<()> {
    let store = &app.store;
    let settings: PricingSettings = store.setting(settings::PRICING)?.unwrap_or_default();
    if !settings.auto_update {
        return Ok(());
    }
    let due = latest_due(daily(&settings), &app.now())?.timestamp();
    let parse = |v: Option<String>| v.and_then(|v| v.parse::<Timestamp>().ok());
    let last_due = parse(store.runtime_get(runtime::PRICING_LAST_AUTO_DUE)?);
    let saved = parse(store.setting_updated_at(settings::PRICING)?);
    if !should_run(due, last_due, saved) {
        return Ok(());
    }
    store.runtime_set(runtime::PRICING_LAST_AUTO_DUE, &due.to_string())?;
    match app.pricing.update(store).await {
        Ok(result) => tracing::info!("automatic price update: {result}"),
        Err(e) => tracing::warn!("automatic price update failed: {e:#}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn runs_once_per_day_after_settings_change() {
        let due = t("2026-11-13T20:00:00Z");
        assert!(should_run(due, None, None));
        assert!(should_run(due, Some(t("2026-11-12T20:00:00Z")), None));
        assert!(!should_run(due, Some(due), None));
        // 設定在觸發時間之後才儲存：等明天。
        assert!(!should_run(due, None, Some(t("2026-11-13T21:00:00Z"))));
        assert!(should_run(due, None, Some(t("2026-11-13T19:00:00Z"))));
    }

    #[test]
    fn next_run_is_after_now() {
        let now: Zoned = "2026-11-13T10:00:00+08:00[Asia/Taipei]".parse().unwrap();
        let s = |hour| PricingSettings {
            auto_update: true,
            hour,
            minute: 0,
        };
        assert_eq!(
            next_run(&s(4), &now).unwrap().to_string(),
            "2026-11-14T04:00:00+08:00[Asia/Taipei]"
        );
        assert_eq!(
            next_run(&s(12), &now).unwrap().to_string(),
            "2026-11-13T12:00:00+08:00[Asia/Taipei]"
        );
        assert!(
            next_run(
                &PricingSettings {
                    auto_update: false,
                    ..s(4)
                },
                &now
            )
            .is_none()
        );
    }
}
