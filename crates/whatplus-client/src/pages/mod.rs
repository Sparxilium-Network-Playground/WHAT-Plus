//! 每頁一個 controller：設定 Slint callback、把伺服器回應轉成畫面資料。

mod confirm;
mod connection;
mod debug_export;
mod destinations;
mod live_preview;
mod machines;
mod prefs;
mod price_list;
mod pricing;
mod push;
mod report_filter;
mod schedule_run;
mod schedules;
mod status;

use whatplus_proto::Response;

use crate::AppWindow;
use crate::ctx::Ctx;

pub fn init(ctx: &Ctx, ui: &AppWindow) {
    confirm::init(ui);
    prefs::init(ctx, ui);
    connection::init(ctx, ui);
    status::init(ctx, ui);
    push::init(ctx, ui);
    schedules::init(ctx, ui);
    destinations::init(ctx, ui);
    pricing::init(ctx, ui);
    price_list::init(ctx, ui);
    machines::init(ctx, ui);
}

/// 連線後載入所有頁面的資料。
pub fn refresh_all(ctx: &Ctx) {
    status::refresh(ctx);
    destinations::refresh(ctx);
    schedules::refresh(ctx);
    pricing::refresh(ctx);
    price_list::search(ctx);
    machines::refresh(ctx);
    report_filter::refresh_machines(ctx);
    crate::analysis::load(ctx);
}

/// 顯示發送到各頻道的結果。
fn show_sent(ctx: &Ctx, resp: Response) {
    let Response::Sent { results } = resp else {
        return;
    };
    let text = results.join("\n");
    if results.iter().any(|r| r.contains("FAILED")) {
        ctx.error(text)
    } else {
        ctx.info(text)
    }
}

/// 刪除前的確認對話框；按下「刪除」後才執行 `on_yes`。
pub fn confirm_delete(ctx: &Ctx, question: &str, on_yes: impl FnOnce() + 'static) {
    confirm::ask(ctx, question, &ctx.t("Delete", "刪除"), on_yes);
}
