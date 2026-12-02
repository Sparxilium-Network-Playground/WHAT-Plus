//! 排程表單的預覽與立即試發：用表單目前的設定（不必先儲存）產生最近一期的報告。

use slint::ComponentHandle;
use whatplus_proto::{Request, Response};

use super::schedules::form_schedule;
use crate::convert::language_from_index;
use crate::ctx::Ctx;
use crate::{AppWindow, ScheduleData};

pub fn init(ctx: &Ctx, ui: &AppWindow) {
    let data = ui.global::<ScheduleData>();
    data.set_preview_language_index(if ctx.zh() { 1 } else { 0 });
    {
        let ctx = ctx.clone();
        data.on_preview_report(move || {
            let Some(ui) = ctx.ui.upgrade() else { return };
            let d = ui.global::<ScheduleData>();
            let req = Request::PreviewSchedule {
                schedule: form_schedule(&d),
                language: language_from_index(d.get_preview_language_index()),
            };
            ctx.call(req, |ctx, ui, resp| {
                if let Response::Preview { text, embed } = resp {
                    let d = ui.global::<ScheduleData>();
                    d.set_embed(crate::embed::to_ui(embed.as_ref(), ctx.zh()));
                    d.set_preview(text.into());
                }
            });
        });
    }
    {
        let ctx = ctx.clone();
        data.on_run_now(move || {
            let Some(ui) = ctx.ui.upgrade() else { return };
            let schedule = form_schedule(&ui.global::<ScheduleData>());
            let count = schedule.destination_ids.len();
            if count == 0 {
                ctx.error(ctx.t("Select at least one channel.", "請至少選一個頻道。"));
                return;
            }
            let question = ctx.t(
                &format!("Send the latest report of this schedule to {count} channel(s) now?"),
                &format!("現在把這個排程最近一期的報告發到 {count} 個頻道？"),
            );
            let call_ctx = ctx.clone();
            let send = ctx.t("Send", "發送");
            super::confirm::ask(&ctx, &question, &send, move || {
                call_ctx.call(Request::RunSchedule { schedule }, |ctx, _, resp| {
                    if let Response::Sent { results } = resp {
                        let text = results.join("\n");
                        if results.iter().any(|r| r.contains("FAILED")) {
                            ctx.error(text)
                        } else {
                            ctx.info(text)
                        }
                    }
                });
            });
        });
    }
}
