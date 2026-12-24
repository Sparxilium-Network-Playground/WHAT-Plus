//! 程式內的確認對話框（取代系統訊息框，顏色才會跟著主題）。
//!
//! 對話框不會阻塞事件迴圈，所以按下確認後要做的事以 closure 保存，等使用者回答再執行。

use std::cell::RefCell;

use slint::ComponentHandle;

use crate::ctx::Ctx;
use crate::{AppWindow, ConfirmData};

type Pending = Box<dyn FnOnce()>;

thread_local! {
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
}

pub fn init(ui: &AppWindow) {
    let data = ui.global::<ConfirmData>();
    {
        let ui = ui.as_weak();
        data.on_accept(move || {
            close(&ui);
            if let Some(action) = PENDING.with(|p| p.borrow_mut().take()) {
                action();
            }
        });
    }
    {
        let ui = ui.as_weak();
        data.on_cancel(move || {
            close(&ui);
            PENDING.with(|p| p.borrow_mut().take());
        });
    }
}

/// 顯示確認對話框（目前都用在刪除、放棄變更，確認按鈕是紅色）；使用者按下確認（`accept` 為按鈕文字）後才執行 `on_accept`。
pub fn ask(ctx: &Ctx, question: &str, accept: &str, on_accept: impl FnOnce() + 'static) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    PENDING.with(|p| *p.borrow_mut() = Some(Box::new(on_accept)));
    let data = ui.global::<ConfirmData>();
    data.set_message(question.into());
    data.set_accept_text(accept.into());
    data.set_open(true);
}

fn close(ui: &slint::Weak<AppWindow>) {
    if let Some(ui) = ui.upgrade() {
        ui.global::<ConfirmData>().set_open(false);
    }
}
