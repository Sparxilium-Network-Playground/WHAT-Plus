//! 每頁一個 controller：設定 Slint callback、把伺服器回應轉成畫面資料。

mod connection;
mod debug_export;
mod destinations;
mod machines;
mod prefs;
mod price_list;
mod pricing;
mod push;
mod report_filter;
mod schedule_run;
mod schedules;
mod status;

use crate::AppWindow;
use crate::ctx::Ctx;

pub fn init(ctx: &Ctx, ui: &AppWindow) {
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

/// 刪除前的確認對話框。
pub fn confirm(_ctx: &Ctx, question: &str) -> bool {
    rfd::MessageDialog::new()
        .set_title("WHAT Plus")
        .set_description(question)
        .set_buttons(rfd::MessageButtons::YesNo)
        .set_level(rfd::MessageLevel::Warning)
        .show()
        == rfd::MessageDialogResult::Yes
}
