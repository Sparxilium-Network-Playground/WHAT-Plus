//! 上傳：連線 → 詢問伺服器最新一筆的時間 → 送出之後（含重疊區間）的紀錄。
//!
//! 以「最新一筆附有計價資料的紀錄」為準：伺服器上還有舊版來源端上傳的紀錄時，
//! 第一次上傳會全部重送，讓伺服器補上計價資料。
//!
//! 伺服器以紀錄內容去重，所以重疊區間重送不會重複計算；伺服器資料庫重建時會自動全部重送。

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use jiff::{SignedDuration, Timestamp};
use whatplus_proto::{MAX_UPLOAD_BATCH, Request, Response};
use whatplus_ssh::client::{ConnectOptions, Connection, unexpected};
use whatplus_ssh::keys::{self, KeyError};

use crate::collect;
use crate::config::{AgentConfig, Paths};

/// 從伺服器最新一筆往前重送的範圍：涵蓋晚寫入的日誌（例如同步較慢的來源）。
const OVERLAP: SignedDuration = SignedDuration::from_hours(24);

#[derive(Debug, Clone)]
pub struct UploadSummary {
    pub sent: usize,
    pub server_records: u64,
}

impl std::fmt::Display for UploadSummary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "OK: sent {} records (server has {})",
            self.sent, self.server_records
        )
    }
}

pub fn load_key(config: &AgentConfig) -> Result<Arc<whatplus_ssh::PrivateKey>> {
    let path = config
        .key_path
        .as_ref()
        .context("no private key selected")?;
    match keys::load_private_key(path, None) {
        Ok(k) => Ok(Arc::new(k)),
        Err(KeyError::NeedsPassphrase) => bail!(
            "{} is protected by a passphrase; the agent runs unattended and needs a key without one",
            path.display()
        ),
        Err(e) => Err(e.into()),
    }
}

pub fn options(
    config: &AgentConfig,
    key: Arc<whatplus_ssh::PrivateKey>,
    known: Option<String>,
) -> Result<ConnectOptions> {
    Ok(ConnectOptions {
        host: config.server_host.trim().to_string(),
        port: config.server_port,
        tunnel: config.tunnel()?,
        key,
        known_fingerprint: known,
        client_name: format!("whatplus-agent/{}", env!("CARGO_PKG_VERSION")),
    })
}

/// 上傳一次，並把時間與結果寫進 state（設定畫面的 Last upload）。
pub async fn run_and_record(
    paths: &Paths,
    config: &AgentConfig,
    full: bool,
) -> Result<UploadSummary> {
    let mut state = paths.load_state();
    state.last_attempt_at = Some(now());
    let result = run_once(config, full).await;
    state.last_result = Some(match &result {
        Ok(s) => {
            state.last_success_at = state.last_attempt_at.clone();
            s.to_string()
        }
        Err(e) => format!("FAILED: {e:#}"),
    });
    if let Err(e) = paths.save_state(&state) {
        tracing::warn!("{e:#}");
    }
    result
}

fn now() -> String {
    let t = Timestamp::now();
    t.round(jiff::Unit::Second).unwrap_or(t).to_string()
}

/// `full = true` 時忽略伺服器狀態，全部重送。
async fn run_once(config: &AgentConfig, full: bool) -> Result<UploadSummary> {
    let missing = config.missing();
    if !missing.is_empty() {
        bail!("not configured: {}", missing.join(", "));
    }
    let key = load_key(config)?;
    let mut conn =
        Connection::connect(options(config, key, config.server_fingerprint.clone())?).await?;

    let latest = match conn.request(Request::UploadState).await? {
        Response::UploadState { latest_priced, .. } => latest_priced,
        other => return Err(unexpected(other).into()),
    };
    let since: Option<Timestamp> = if full {
        None
    } else {
        latest.and_then(|t| t.checked_sub(OVERLAP).ok())
    };

    let (records, summaries) = tokio::task::spawn_blocking(collect::load_all).await?;
    for s in summaries.iter().filter(|s| s.error.is_some()) {
        tracing::warn!(source = %s.name, "reading usage failed: {}", s.error.as_deref().unwrap_or(""));
    }
    let records = collect::since(records, since);
    let sent = records.len();
    for chunk in records.chunks(MAX_UPLOAD_BATCH) {
        match conn
            .request(Request::Upload {
                records: chunk.to_vec(),
            })
            .await?
        {
            Response::Uploaded { .. } => {}
            other => return Err(unexpected(other).into()),
        }
    }
    let server_records = match conn.request(Request::UploadState).await? {
        Response::UploadState { records, .. } => records,
        _ => 0,
    };
    conn.close().await;
    Ok(UploadSummary {
        sent,
        server_records,
    })
}
