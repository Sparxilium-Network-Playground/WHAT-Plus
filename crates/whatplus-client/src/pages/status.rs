//! 伺服器狀態頁。

use slint::{ComponentHandle, ModelRc, VecModel};
use whatplus_proto::{Request, Response, WebSocketStatus};

use crate::ctx::Ctx;
use crate::{AppWindow, KeyValueRow, StatusData};

pub fn init(ctx: &Ctx, ui: &AppWindow) {
    let ctx = ctx.clone();
    ui.global::<StatusData>().on_refresh(move || refresh(&ctx));
}

pub fn refresh(ctx: &Ctx) {
    ctx.call(Request::Status, |ctx, ui, resp| {
        let Response::Status { status: s } = resp else {
            return;
        };
        if ctx.cache().timezone != s.timezone {
            // 下次送出時間與期間都以伺服器時區計算。
            ctx.cache().timezone = s.timezone.clone();
            super::push::update_labels(ctx, ui);
            super::schedules::update_rows(ctx, ui);
        }
        let dash = |v: Option<String>| v.unwrap_or_else(|| "-".into());
        let websocket = websocket_text(ctx, s.websocket.as_ref());
        let rows = [
            (ctx.t("Server version", "伺服器版本"), s.server_version),
            (ctx.t("Time zone", "時區"), s.timezone),
            (ctx.t("Host fingerprint", "伺服器指紋"), s.host_fingerprint),
            ("Discord".to_string(), s.discord),
            (ctx.t("Machines", "來源機器"), s.agents.to_string()),
            (ctx.t("Usage records", "用量紀錄"), s.records.to_string()),
            (
                ctx.t("IP allowlist", "IP 白名單"),
                s.allowed_cidrs.join(", "),
            ),
            (
                ctx.t("Internet agents (WebSocket)", "外網來源端（WebSocket）"),
                websocket,
            ),
            (ctx.t("Last report", "最近一次報告"), dash(s.last_report_at)),
            (ctx.t("Last result", "最近結果"), dash(s.last_report_result)),
        ];
        let rows: Vec<KeyValueRow> = rows
            .into_iter()
            .map(|(k, v)| KeyValueRow {
                key: k.into(),
                value: v.into(),
            })
            .collect();
        ui.global::<StatusData>()
            .set_rows(ModelRc::new(VecModel::from(rows)));
    });
}

/// WebSocket 入口的唯讀說明。設定只能在伺服器的設定精靈修改。
fn websocket_text(ctx: &Ctx, ws: Option<&WebSocketStatus>) -> String {
    match ws {
        None => ctx.t(
            "unknown (the server is older than 0.2.12)",
            "未知（伺服器版本早於 0.2.12）",
        ),
        Some(WebSocketStatus { port: None, .. }) => ctx.t(
            "off. To turn it on, run setup on the server: Setup, step 6 (docs/REMOTE-AGENT.md)",
            "關閉。要開啟請在伺服器執行設定精靈：Setup 的第 6 步（docs/REMOTE-AGENT.md）",
        ),
        Some(WebSocketStatus {
            port: Some(port),
            trusted_proxies,
        }) => {
            let proxies = if trusted_proxies.is_empty() {
                ctx.t("none", "無")
            } else {
                trusted_proxies.join(", ")
            };
            format!(
                "{} {port}{} {proxies}",
                ctx.t("on, port", "開啟，port"),
                ctx.t("; trusted proxies:", "；信任的代理："),
            )
        }
    }
}
