//! `run` 模式：設定完成後依間隔上傳；尚未設定時只等待（不連線）。

use std::time::Duration;

use crate::config::Paths;
use crate::upload;

/// 每次檢查設定的間隔；設定在 TUI 改了之後最晚這麼久會生效。
const CHECK: Duration = Duration::from_secs(30);

pub async fn run(paths: Paths) {
    let mut waited = Duration::MAX; // 啟動時立刻上傳一次
    let mut warned = false;
    loop {
        let config = match paths.load_config() {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("{e:#}");
                tokio::time::sleep(CHECK).await;
                continue;
            }
        };
        let missing = config.missing();
        if !missing.is_empty() {
            if !warned {
                tracing::warn!(
                    "waiting for configuration ({}); run the admin TUI: docker compose exec agent whatplus-agent admin",
                    missing.join(", ")
                );
                warned = true;
            }
            tokio::time::sleep(CHECK).await;
            continue;
        }
        warned = false;

        let interval = Duration::from_secs(u64::from(config.interval()) * 60);
        if waited >= interval {
            waited = Duration::ZERO;
            match upload::run_and_record(&paths, &config, false).await {
                Ok(s) => tracing::info!(
                    sent = s.sent,
                    server_records = s.server_records,
                    "upload finished"
                ),
                Err(e) => tracing::warn!("upload failed: {e:#}"),
            }
            crate::memory::release_free_memory();
        }
        tokio::time::sleep(CHECK).await;
        waited = waited.saturating_add(CHECK);
    }
}
