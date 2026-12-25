//! 立即發送頁：設定變更後自動更新預覽，確認後發送。

use slint::ComponentHandle;
use whatplus_proto::{Language, ManualRange, Request};

use super::live_preview::LivePreview;
use crate::convert::{
    checked_ids, checked_names, content_from_ui, date_from_ui, date_to_ui, destination_checks,
    language_from_index, range_from_index,
};
use crate::ctx::Ctx;
use crate::{AppWindow, PushData, schedule_time};

thread_local! {
    static PREVIEW: LivePreview = LivePreview::default();
}

pub fn init(ctx: &Ctx, ui: &AppWindow) {
    let data = ui.global::<PushData>();
    data.set_language_index(if ctx.zh() { 1 } else { 0 });
    // 自訂日期的預設值：最近 7 天。
    let today = jiff::Zoned::now().date();
    let since = today.checked_sub(jiff::Span::new().days(6));
    data.set_custom_since(date_to_ui(since.unwrap_or(today)));
    data.set_custom_until(date_to_ui(today));
    {
        let ctx = ctx.clone();
        data.on_opened(move || {
            super::destinations::refresh(&ctx);
            edited(&ctx);
        });
    }
    {
        let ctx = ctx.clone();
        data.on_edited(move || edited(&ctx));
    }
    {
        let ctx = ctx.clone();
        data.on_channels_edited(move || {
            if let Some(ui) = ctx.ui.upgrade() {
                update_labels(&ctx, &ui);
            }
        });
    }
    {
        let ctx = ctx.clone();
        data.on_send_report(move || {
            let Some(ui) = ctx.ui.upgrade() else { return };
            let d = ui.global::<PushData>();
            let req = Request::SendReport {
                range: selected_range(&ctx, &d),
                content: report_content(&d),
                destination_ids: checked_ids(&d.get_destinations()),
                language: send_language(d.get_send_language_index()),
            };
            ctx.call_result(req, |ctx, _, result| match result {
                Ok(resp) => super::show_sent(ctx, resp),
                Err(e) => ctx.error(explain(ctx, e)),
            });
        });
    }
}

fn edited(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    update_labels(ctx, &ui);
    ui.global::<PushData>().set_preview_loading(true);
    PREVIEW.with(|p| {
        p.schedule(ctx, preview_request, |ctx, ui, result| {
            let d = ui.global::<PushData>();
            d.set_preview_loading(false);
            match result {
                Ok((embeds, text)) => {
                    d.set_embeds(embeds);
                    d.set_preview(text.into());
                    d.set_preview_error("".into());
                }
                Err(e) => d.set_preview_error(explain(ctx, e).into()),
            }
        })
    });
}

fn selected_range(ctx: &Ctx, d: &PushData) -> ManualRange {
    let now = schedule_time::server_now(&ctx.cache().timezone).unwrap_or_else(jiff::Zoned::now);
    let custom = (
        date_from_ui(&d.get_custom_since()),
        date_from_ui(&d.get_custom_until()),
    );
    range_from_index(d.get_range_index(), custom, now.date())
}

/// 舊版伺服器看不懂「今年」與自訂日期，改成告訴使用者怎麼處理。
fn explain(ctx: &Ctx, error: String) -> String {
    if error.contains("unsupported request") {
        ctx.t(
            "The server is too old for this period. Update the server to 0.2.20 or later, or choose another period.",
            "伺服器版本太舊，不支援這個期間。請把伺服器更新到 0.2.20 以上，或改選其他期間。",
        )
    } else {
        error
    }
}

fn preview_request(ctx: &Ctx, ui: &AppWindow) -> Request {
    let d = ui.global::<PushData>();
    Request::PreviewReport {
        range: selected_range(ctx, &d),
        content: report_content(&d),
        language: send_language(d.get_send_language_index())
            .unwrap_or_else(|| language_from_index(d.get_language_index())),
    }
}

/// 依目前的設定更新摘要文字；設定變了就取消等待中的發送確認。
pub fn update_labels(ctx: &Ctx, ui: &AppWindow) {
    let d = ui.global::<PushData>();
    d.set_armed(false);
    let now = schedule_time::server_now(&ctx.cache().timezone);
    let range = now.and_then(|n| schedule_time::range_label(selected_range(ctx, &d), &n));
    d.set_range_label(range.unwrap_or_default().into());
    d.set_scope_summary(
        super::report_filter::summary(ctx, &d.get_filter_sources(), &d.get_filter_machines())
            .into(),
    );
    let names = checked_names(&d.get_destinations());
    d.set_selected_count(names.len() as i32);
    d.set_selected_names(names.join(&ctx.t(", ", "、")).into());
    let label = match names.len() {
        0 => ctx.t("Select a channel first", "先選頻道"),
        1 => ctx.t("Send to 1 channel", "發送到 1 個頻道"),
        n => ctx.t(
            &format!("Send to {n} channels"),
            &format!("發送到 {n} 個頻道"),
        ),
    };
    d.set_send_label(label.into());
}

fn report_content(d: &PushData) -> whatplus_proto::ReportContent {
    let filter = super::report_filter::from_ui(&d.get_filter_sources(), &d.get_filter_machines());
    content_from_ui(&d.get_content(), filter)
}

/// 發送語言選單：0＝各頻道自己的語言（`None`），其餘依序為 English、繁體中文。
fn send_language(index: i32) -> Option<Language> {
    (index > 0).then(|| language_from_index(index - 1))
}

/// 目的地清單更新後重建勾選清單（保留原本的勾選）。
pub fn update_destinations(ctx: &Ctx, ui: &AppWindow) {
    let d = ui.global::<PushData>();
    let checked = checked_ids(&d.get_destinations());
    d.set_destinations(destination_checks(
        &ctx.cache().destinations,
        &checked,
        ctx.zh(),
    ));
    update_labels(ctx, ui);
}
