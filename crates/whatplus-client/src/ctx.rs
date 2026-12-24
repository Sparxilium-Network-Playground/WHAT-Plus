//! 各頁 controller 共用的狀態與小工具。

use std::sync::{Arc, Mutex};

use slint::{ComponentHandle, Weak};
use whatplus_proto::{Destination, DiscordGuild, Request, Response, Schedule};

use crate::AppWindow;
use crate::backend::Backend;
use crate::settings::{ClientSettings, SettingsStore};
use crate::{StatusBar, debug_log, i18n};

/// 多個頁面共用的伺服器資料。
#[derive(Default)]
pub struct Cache {
    pub destinations: Vec<Destination>,
    pub schedules: Vec<Schedule>,
    pub guilds: Vec<DiscordGuild>,
    /// 來源機器名稱（報告篩選用）。
    pub machines: Vec<String>,
    /// 伺服器時區（IANA 名稱）。
    pub timezone: String,
    /// 排程表單載入時的內容，用來判斷有沒有未儲存的變更。
    pub schedule_baseline: Option<Schedule>,
    /// 使用者按了「新增排程」，表單不是停在既有的排程上。
    pub creating_schedule: bool,
}

#[derive(Clone)]
pub struct Ctx {
    pub cache: Arc<Mutex<Cache>>,
    pub ui: Weak<AppWindow>,
    pub backend: Arc<Backend>,
    pub settings: Arc<Mutex<ClientSettings>>,
    pub store: Arc<SettingsStore>,
}

impl Ctx {
    pub fn settings(&self) -> ClientSettings {
        self.settings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn update_settings(&self, f: impl FnOnce(&mut ClientSettings)) {
        let snapshot = {
            let mut s = self.settings.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut s);
            s.clone()
        };
        if let Err(e) = self.store.save(&snapshot) {
            self.error(format!("{e:#}"));
        }
    }

    pub fn cache(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn zh(&self) -> bool {
        self.settings().language == "zh-TW"
    }

    /// Rust 端產生的文字：依介面語言選一個。
    pub fn t(&self, en: &str, zh: &str) -> String {
        i18n::pick(self.zh(), en, zh)
    }

    pub fn info(&self, msg: impl Into<String>) {
        self.set_message(msg.into(), false);
    }

    pub fn error(&self, msg: impl Into<String>) {
        self.set_message(msg.into(), true);
    }

    /// 清掉上一則訊息。連線狀態只顯示在標題列，不再重複成一則訊息；`log` 只寫進除錯記錄。
    pub fn clear_message(&self, log: &str) {
        debug_log::record("INFO", log);
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<StatusBar>().set_message("".into());
        }
    }

    fn set_message(&self, msg: String, is_error: bool) {
        debug_log::record(if is_error { "ERROR" } else { "INFO" }, &msg);
        if let Some(ui) = self.ui.upgrade() {
            let bar = ui.global::<StatusBar>();
            bar.set_message(msg.into());
            bar.set_message_is_error(is_error);
        }
    }

    fn set_busy(&self, busy: bool) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<StatusBar>().set_busy(busy);
        }
    }

    /// 送出請求；成功時在 UI 執行緒呼叫 `on_ok`，失敗時顯示錯誤。
    pub fn call(
        &self,
        req: Request,
        on_ok: impl FnOnce(&Ctx, &AppWindow, Response) + Send + 'static,
    ) {
        self.call_result(req, move |ctx, ui, result| match result {
            Ok(resp) => on_ok(ctx, ui, resp),
            Err(e) => ctx.error(e),
        });
    }

    /// 送出請求；成功或失敗都在 UI 執行緒呼叫 `done`（錯誤不會自動顯示）。
    pub fn call_result(
        &self,
        req: Request,
        done: impl FnOnce(&Ctx, &AppWindow, Result<Response, String>) + Send + 'static,
    ) {
        self.set_busy(true);
        self.call_quiet(req, move |ctx, ui, result| {
            ctx.set_busy(false);
            done(ctx, ui, result);
        });
    }

    /// 同 `call_result`，但不顯示「處理中」也不停用按鈕（自動更新的預覽用）。
    pub fn call_quiet(
        &self,
        req: Request,
        done: impl FnOnce(&Ctx, &AppWindow, Result<Response, String>) + Send + 'static,
    ) {
        let ctx = self.clone();
        let kind = debug_log::request_kind(&req);
        let started = std::time::Instant::now();
        self.backend
            .spawn(self.backend.request(req), move |result| {
                let ms = started.elapsed().as_millis();
                match &result {
                    Ok(_) => debug_log::record("DEBUG", &format!("{kind}: ok ({ms} ms)")),
                    Err(e) => debug_log::record("WARN", &format!("{kind}: failed ({ms} ms): {e}")),
                }
                let Some(ui) = ctx.ui.upgrade() else { return };
                done(&ctx, &ui, result.map_err(|e| e.to_string()));
            });
    }
}
