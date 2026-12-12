//! 管理客戶端：除錯資料（文字），讓使用者匯出後回報問題。
//!
//! 不含任何祕密：沒有 Discord token、私鑰或重啟 token。包含機器名稱、IP 與 log。

use std::fmt::Write;

use jiff::Timestamp;
use whatplus_proto::{MIN_PROTOCOL_VERSION, PROTOCOL_VERSION, Response};

use super::ApiResult;
use crate::app::App;
use crate::db::{runtime, settings};
use crate::{logbuf, pricing};

/// 匯出的 log 行數上限。
const LOG_LINES: usize = 1000;

pub fn get(app: &App) -> ApiResult {
    Ok(Response::Diagnostics { text: build(app)? })
}

fn build(app: &App) -> anyhow::Result<String> {
    let store = &app.store;
    let rt = |key: &str| -> anyhow::Result<String> {
        Ok(store.runtime_get(key)?.unwrap_or_else(|| "-".into()))
    };
    let mut out = String::new();

    writeln!(out, "## Server")?;
    writeln!(out, "version: {}", env!("CARGO_PKG_VERSION"))?;
    writeln!(out, "protocol: {MIN_PROTOCOL_VERSION}..={PROTOCOL_VERSION}")?;
    writeln!(out, "now: {}", app.now().strftime("%Y-%m-%d %H:%M:%S %:z"))?;
    writeln!(out, "timezone: {}", app.settings.timezone_name)?;
    writeln!(out, "started at: {}", rt(runtime::DAEMON_STARTED_AT)?)?;
    writeln!(out, "discord: {}", rt(runtime::DISCORD_STATUS)?)?;
    writeln!(
        out,
        "last report: {} {}",
        rt(runtime::LAST_REPORT_AT)?,
        rt(runtime::LAST_REPORT_RESULT)?
    )?;
    writeln!(out, "allowlist: {}", store.allowed_networks()?.join(", "))?;
    writeln!(out, "last refused: {}", rt(runtime::LAST_REFUSED)?)?;

    writeln!(out, "\n## Prices")?;
    let table = app.pricing.table();
    writeln!(out, "price list: {}", pricing::describe(table.origin()))?;
    writeln!(out, "table id: {}", rt(runtime::PRICING_TABLE_ID)?)?;
    writeln!(
        out,
        "last update: {} {}",
        rt(runtime::PRICING_LAST_ATTEMPT_AT)?,
        rt(runtime::PRICING_LAST_RESULT)?
    )?;
    let auto: whatplus_proto::PricingSettings =
        store.setting(settings::PRICING)?.unwrap_or_default();
    writeln!(
        out,
        "automatic update: {} {:02}:{:02}",
        if auto.auto_update { "on" } else { "off" },
        auto.hour,
        auto.minute
    )?;
    let (priced, legacy) = store.pricing_counts()?;
    writeln!(out, "records priced by the server: {priced}")?;
    writeln!(out, "records priced by older agents: {legacy}")?;

    writeln!(out, "\n## Machines")?;
    for k in store.list_keys()? {
        writeln!(
            out,
            "{} [{}] {} {} records={} last_seen={} from={} via={} client={} cidrs={}",
            k.name,
            k.role.as_str(),
            k.fingerprint,
            if k.enabled { "enabled" } else { "disabled" },
            k.record_count,
            k.last_seen_at.as_deref().unwrap_or("-"),
            k.last_seen_ip.as_deref().unwrap_or("-"),
            k.last_seen_entry.map(|e| e.as_str()).unwrap_or("-"),
            k.last_client.as_deref().unwrap_or("-"),
            k.allowed_cidrs.join(",")
        )?;
    }

    writeln!(out, "\n## Records by machine, source and model")?;
    writeln!(
        out,
        "machine | source | model | records | from older agents | no price | cost USD | last record"
    )?;
    for r in store.usage_breakdown()? {
        let last = Timestamp::from_millisecond(r.last_ts_ms)
            .map(|t| {
                t.to_zoned(app.settings.timezone.clone())
                    .strftime("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|_| "-".into());
        writeln!(
            out,
            "{} | {} | {} | {} | {} | {} | {:.4} | {}",
            r.agent, r.source, r.model, r.records, r.legacy, r.missing, r.cost_usd, last
        )?;
    }

    writeln!(out, "\n## Recent server log (last {LOG_LINES} lines)")?;
    for line in logbuf::recent(LOG_LINES) {
        writeln!(out, "{line}")?;
    }
    Ok(out)
}
