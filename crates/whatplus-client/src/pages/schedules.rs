//! 排程頁：清單、編輯表單、未儲存的變更。

use slint::{ComponentHandle, ModelRc, VecModel};
use whatplus_proto::{
    RUN_MISSED, RUN_WAITING, ReportContent, Request, Response, Schedule, ScheduleKind,
};

use super::{report_filter, schedule_run};
use crate::convert::{
    checked_ids, checked_names, content_from_ui, content_to_ui, destination_checks,
    schedule_fields, schedule_kind, schedule_summary,
};
use crate::ctx::Ctx;
use crate::{AppWindow, ScheduleData, ScheduleRow, schedule_time};

/// 預覽分頁的索引。
const TAB_PREVIEW: i32 = 2;

pub fn init(ctx: &Ctx, ui: &AppWindow) {
    clear_form(ctx, ui);
    let data = ui.global::<ScheduleData>();
    {
        let ctx = ctx.clone();
        data.on_opened(move || {
            refresh(&ctx);
            if let Some(ui) = ctx.ui.upgrade() {
                edited(&ctx, &ui);
            }
        });
    }
    {
        let ctx = ctx.clone();
        data.on_edited(move || {
            if let Some(ui) = ctx.ui.upgrade() {
                edited(&ctx, &ui);
            }
        });
    }
    {
        let ctx = ctx.clone();
        data.on_new_schedule(move || {
            leave_form(&ctx, |ctx, ui| {
                clear_form(ctx, ui);
                ctx.cache().creating_schedule = true;
            })
        });
    }
    {
        let ctx = ctx.clone();
        data.on_select(move |id| {
            let Some(ui) = ctx.ui.upgrade() else { return };
            if ui.global::<ScheduleData>().get_selected() == id {
                return;
            }
            leave_form(&ctx, move |ctx, ui| {
                let found = find(ctx, id);
                if let Some(s) = found {
                    fill_form(ctx, ui, &s);
                }
            });
        });
    }
    {
        let ctx = ctx.clone();
        data.on_save(move || save(&ctx));
    }
    schedule_run::init(ctx, ui);
    {
        let ctx = ctx.clone();
        data.on_delete(move || delete(&ctx));
    }
}

fn find(ctx: &Ctx, id: i32) -> Option<Schedule> {
    let cache = ctx.cache();
    cache.schedules.iter().find(|s| s.id == id as i64).cloned()
}

/// 換掉表單內容之前，先確認要不要放棄還沒儲存的變更。
fn leave_form(ctx: &Ctx, next: impl FnOnce(&Ctx, &AppWindow) + 'static) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    if !is_changed(ctx, &ui) {
        next(ctx, &ui);
        return;
    }
    let question = ctx.t(
        "This schedule has unsaved changes. Discard them?",
        "這個排程有未儲存的變更，要放棄嗎？",
    );
    let call_ctx = ctx.clone();
    super::confirm::ask(
        ctx,
        &question,
        &ctx.t("Discard", "放棄變更"),
        move || {
            if let Some(ui) = call_ctx.ui.upgrade() {
                next(&call_ctx, &ui);
            }
        },
    );
}

fn is_changed(ctx: &Ctx, ui: &AppWindow) -> bool {
    let form = form_schedule(&ui.global::<ScheduleData>());
    ctx.cache().schedule_baseline.as_ref() != Some(&form)
}

/// 記下表單剛載入的內容，之後用來判斷有沒有變更。
fn set_baseline(ctx: &Ctx, ui: &AppWindow) {
    let form = form_schedule(&ui.global::<ScheduleData>());
    ctx.cache().schedule_baseline = Some(form);
    edited(ctx, ui);
}

fn clear_form(ctx: &Ctx, ui: &AppWindow) {
    let blank = Schedule {
        id: -1,
        name: ctx.t("Daily report", "每日報告"),
        kind: ScheduleKind::Daily { hour: 9, minute: 0 },
        destination_ids: Vec::new(),
        content: ReportContent::default(),
        enabled: true,
        last_run_at: None,
        last_result: None,
    };
    fill_form(ctx, ui, &blank);
    ui.global::<ScheduleData>().set_tab(0);
}

fn fill_form(ctx: &Ctx, ui: &AppWindow, s: &Schedule) {
    let d = ui.global::<ScheduleData>();
    let (kind, weekday, hour, minute) = schedule_fields(s.kind);
    let known = ctx.cache().machines.clone();
    d.set_preview("".into());
    d.set_preview_error("".into());
    d.set_selected(s.id as i32);
    d.set_name(s.name.clone().into());
    d.set_kind_index(kind);
    d.set_weekday_index(weekday);
    d.set_hour(hour);
    d.set_minute(minute);
    d.set_enabled(s.enabled);
    d.set_filter_sources(report_filter::sources_ui(&s.content.filter));
    d.set_filter_machines(report_filter::machines_ui(&known, &s.content.filter));
    d.set_content(content_to_ui(s.content.clone()));
    d.set_destinations(destination_checks(
        &ctx.cache().destinations,
        &s.destination_ids,
        ctx.zh(),
    ));
    ctx.cache().creating_schedule = false;
    set_baseline(ctx, ui);
}

/// 表單目前的內容（還沒儲存也可以用來預覽、試發）。
pub(super) fn form_schedule(d: &ScheduleData) -> Schedule {
    Schedule {
        id: d.get_selected().max(0) as i64,
        name: d.get_name().trim().to_string(),
        kind: schedule_kind(
            d.get_kind_index(),
            d.get_weekday_index(),
            d.get_hour(),
            d.get_minute(),
        ),
        destination_ids: checked_ids(&d.get_destinations()),
        content: content_from_ui(
            &d.get_content(),
            report_filter::from_ui(&d.get_filter_sources(), &d.get_filter_machines()),
        ),
        enabled: d.get_enabled(),
        last_run_at: None,
        last_result: None,
    }
}

/// 表單有變動：更新摘要文字與未儲存狀態，取消等待中的試發確認，需要時更新預覽。
fn edited(ctx: &Ctx, ui: &AppWindow) {
    update_labels(ctx, ui);
    if ui.global::<ScheduleData>().get_tab() == TAB_PREVIEW {
        schedule_run::update_preview(ctx, ui);
    }
}

pub fn update_labels(ctx: &Ctx, ui: &AppWindow) {
    let d = ui.global::<ScheduleData>();
    let form = form_schedule(&d);
    let timezone = ctx.cache().timezone.clone();
    d.set_armed(false);
    d.set_dirty(d.get_selected() < 0 || is_changed(ctx, ui));
    d.set_next_run(next_text(ctx, &form).into());
    let coverage = match form.kind {
        ScheduleKind::Daily { .. } => ctx.t("the previous day", "前一天"),
        ScheduleKind::Weekly { .. } => ctx.t("the previous 7 days", "前 7 天"),
        ScheduleKind::Monthly { .. } => ctx.t("the previous month", "上個月"),
    };
    d.set_coverage(coverage.into());
    d.set_last_run(last_text(ctx, find(ctx, d.get_selected()), &timezone).into());
    d.set_timezone(timezone.into());
    d.set_scope_summary(
        report_filter::summary(ctx, &d.get_filter_sources(), &d.get_filter_machines()).into(),
    );
    let names = checked_names(&d.get_destinations());
    d.set_selected_count(names.len() as i32);
    d.set_selected_names(names.join(&ctx.t(", ", "、")).into());
}

/// 上次執行的結果。伺服器在「等待第一次發送」時也會記錄時間，所以一定要看結果才知道有沒有送出。
fn last_text(ctx: &Ctx, schedule: Option<Schedule>, timezone: &str) -> String {
    let Some(s) = schedule else {
        return "-".into();
    };
    let (Some(time), Some(result)) = (s.last_run_at, s.last_result) else {
        // 還沒執行過，或伺服器版本太舊沒有提供結果。
        return "-".into();
    };
    if result == RUN_WAITING {
        return ctx.t("not sent yet", "尚未送出");
    }
    let outcome = if result == RUN_MISSED {
        ctx.t("missed", "錯過")
    } else if result.contains("FAILED") {
        ctx.t("failed", "發送失敗")
    } else {
        ctx.t("sent", "已送出")
    };
    format!(
        "{} {outcome}",
        schedule_time::recorded(&time, timezone, ctx.zh())
    )
}

fn next_text(ctx: &Ctx, s: &Schedule) -> String {
    if !s.enabled {
        return ctx.t("Off", "已停用");
    }
    schedule_time::server_now(&ctx.cache().timezone)
        .and_then(|now| schedule_time::next_run(s.kind, &now))
        .map_or_else(|| "-".into(), |t| schedule_time::short(&t, ctx.zh()))
}

fn save(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let schedule = form_schedule(&ui.global::<ScheduleData>());
    let mut saved = schedule.clone();
    ctx.call(Request::SaveSchedule { schedule }, move |ctx, ui, resp| {
        let d = ui.global::<ScheduleData>();
        // 等待回應時如果已經換到別的排程，就不要動目前的表單。
        if let Response::Saved { id } = resp
            && d.get_selected().max(0) as i64 == saved.id
        {
            d.set_selected(id as i32);
            saved.id = id;
            let mut cache = ctx.cache();
            cache.schedule_baseline = Some(saved);
            cache.creating_schedule = false;
        }
        ctx.info(ctx.t("Schedule saved.", "排程已儲存。"));
        refresh(ctx);
    });
}

fn delete(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let d = ui.global::<ScheduleData>();
    let id = d.get_selected() as i64;
    if id <= 0 {
        return;
    }
    // 用已儲存的名稱，表單裡的名稱可能還沒儲存。
    let name = find(ctx, id as i32).map_or_else(|| d.get_name().to_string(), |s| s.name);
    let question = format!("{} \"{name}\"?", ctx.t("Delete schedule", "刪除排程"));
    let call_ctx = ctx.clone();
    super::confirm_delete(ctx, &question, move || {
        call_ctx.call(Request::DeleteSchedule { id }, |ctx, ui, _| {
            clear_form(ctx, ui);
            refresh(ctx);
        });
    });
}

pub fn refresh(ctx: &Ctx) {
    ctx.call(Request::ListSchedules, |ctx, ui, resp| {
        let Response::Schedules { schedules } = resp else {
            return;
        };
        ctx.cache().schedules = schedules;
        update_rows(ctx, ui);
        // 還沒選排程、也不是正在新增時，直接打開第一個。
        let first = ctx.cache().schedules.first().cloned();
        if let Some(s) = first
            && ui.global::<ScheduleData>().get_selected() < 0
            && !ctx.cache().creating_schedule
            && !is_changed(ctx, ui)
        {
            fill_form(ctx, ui, &s);
        }
    });
}

/// 用已經取得的排程重建清單與摘要文字。
pub fn update_rows(ctx: &Ctx, ui: &AppWindow) {
    let schedules = ctx.cache().schedules.clone();
    let rows: Vec<ScheduleRow> = schedules
        .iter()
        .map(|s| ScheduleRow {
            id: s.id as i32,
            name: s.name.clone().into(),
            summary: schedule_summary(s.kind, ctx.zh()).into(),
            next: next_text(ctx, s).into(),
            enabled: s.enabled,
        })
        .collect();
    ui.global::<ScheduleData>()
        .set_rows(ModelRc::new(VecModel::from(rows)));
    update_labels(ctx, ui);
}

/// 目的地清單更新後重建表單中的勾選清單（保留原本的勾選）。
pub fn update_destinations(ctx: &Ctx, ui: &AppWindow) {
    let d = ui.global::<ScheduleData>();
    let mut checked = checked_ids(&d.get_destinations());
    if !is_changed(ctx, ui) {
        // 頻道清單比排程晚載入時，表單裡還沒有可以勾的頻道；沒改過的表單以伺服器的設定為準。
        if let Some(s) = find(ctx, d.get_selected()) {
            checked = s.destination_ids;
        }
        d.set_destinations(destination_checks(
            &ctx.cache().destinations,
            &checked,
            ctx.zh(),
        ));
        let form = form_schedule(&d);
        ctx.cache().schedule_baseline = Some(form);
    } else {
        d.set_destinations(destination_checks(
            &ctx.cache().destinations,
            &checked,
            ctx.zh(),
        ));
    }
    update_labels(ctx, ui);
}
