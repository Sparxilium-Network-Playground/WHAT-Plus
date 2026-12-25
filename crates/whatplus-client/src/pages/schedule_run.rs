//! 排程表單的預覽與試發：用表單目前的設定（不必先儲存）產生最近一期的報告。

use slint::ComponentHandle;
use whatplus_proto::Request;

use super::live_preview::LivePreview;
use super::schedules::form_schedule;
use crate::convert::language_from_index;
use crate::ctx::Ctx;
use crate::{AppWindow, ScheduleData};

thread_local! {
    static PREVIEW: LivePreview = LivePreview::default();
}

pub fn init(ctx: &Ctx, ui: &AppWindow) {
    let data = ui.global::<ScheduleData>();
    data.set_preview_language_index(if ctx.zh() { 1 } else { 0 });
    let ctx = ctx.clone();
    data.on_run_now(move || {
        let Some(ui) = ctx.ui.upgrade() else { return };
        let schedule = form_schedule(&ui.global::<ScheduleData>());
        ctx.call(Request::RunSchedule { schedule }, |ctx, _, resp| {
            super::show_sent(ctx, resp)
        });
    });
}

pub fn update_preview(ctx: &Ctx, ui: &AppWindow) {
    ui.global::<ScheduleData>().set_preview_loading(true);
    PREVIEW.with(|p| {
        p.schedule(ctx, preview_request, |_, ui, result| {
            let d = ui.global::<ScheduleData>();
            d.set_preview_loading(false);
            match result {
                Ok((embeds, text)) => {
                    d.set_embeds(embeds);
                    d.set_preview(text.into());
                    d.set_preview_error("".into());
                }
                Err(e) => d.set_preview_error(e.into()),
            }
        })
    });
}

fn preview_request(_: &Ctx, ui: &AppWindow) -> Request {
    let d = ui.global::<ScheduleData>();
    Request::PreviewSchedule {
        schedule: form_schedule(&d),
        language: language_from_index(d.get_preview_language_index()),
    }
}
