//! 分析面板：向伺服器查詢（伺服器依來源與機器篩選並計算），再把結果畫到各頁。
//!
//! 狀態（表格排序、最後一次的查詢編號）只在 UI 執行緒使用，放在 thread-local。

mod blocks;
mod chart;
mod common;
mod format;
mod groups;
mod overview;
mod overview_range;
mod reports;
mod share;
mod table;
mod today;

use std::cell::RefCell;

use slint::{ComponentHandle, Model};
use what_core::Source;
use what_query::{AnalysisFilter, AnalysisQuery, AnalysisResult, RangePreset};
use whatplus_proto::{Request, Response};

use crate::ctx::Ctx;
use crate::{
    Analysis, AppWindow, BlocksData, GroupData, Nav, Page, ReportData, StatusBar, TodayUsage,
};
use common::{Vc, strings};
use table::SortableTable;

#[derive(Default)]
struct State {
    report: SortableTable,
    projects: SortableTable,
    sessions: SortableTable,
    blocks: SortableTable,
    /// 每次查詢加一；較舊的回應（使用者已經換頁或改篩選）直接丟棄。
    seq: u64,
    /// 今日用量列的查詢編號（與頁面查詢分開計）。
    today_seq: u64,
    /// 最近一次總覽查詢的範圍。
    overview_range: Option<RangePreset>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

pub fn init(ctx: &Ctx, ui: &AppWindow) {
    set_machine_options(ctx, ui, &[]);
    let zh = ctx.zh();
    reports::current_range(ui, zh);
    groups::current_range(ui, zh);
    overview_range::init(ui, zh);

    let c = ctx.clone();
    ui.global::<Analysis>().on_load(move || load(&c));

    let report = ui.global::<ReportData>();
    let w = ui.as_weak();
    report.on_granularity_changed(move || {
        if let Some(ui) = w.upgrade() {
            let d = ui.global::<ReportData>();
            d.set_range_index(reports::default_range_index(reports::granularity(
                d.get_granularity(),
            )));
        }
    });
    let w = ui.as_weak();
    report.on_sort(move |col, asc| {
        if let Some(ui) = w.upgrade() {
            let rows = with_state(|s| {
                s.report.sort(col as usize, asc);
                s.report.model()
            });
            ui.global::<ReportData>().set_rows(rows);
        }
    });
    let c = ctx.clone();
    report.on_export(move || {
        export(&c, "report", |s| &s.report, reports::headers);
    });

    let group = ui.global::<GroupData>();
    let w = ui.as_weak();
    group.on_sort_projects(move |col, asc| {
        if let Some(ui) = w.upgrade() {
            let rows = with_state(|s| {
                s.projects.sort(col as usize, asc);
                s.projects.model()
            });
            ui.global::<GroupData>().set_project_rows(rows);
        }
    });
    let w = ui.as_weak();
    group.on_sort_sessions(move |col, asc| {
        if let Some(ui) = w.upgrade() {
            let rows = with_state(|s| {
                s.sessions.sort(col as usize, asc);
                s.sessions.model()
            });
            ui.global::<GroupData>().set_session_rows(rows);
        }
    });
    let c = ctx.clone();
    group.on_export_projects(move || {
        export(&c, "projects", |s| &s.projects, |vc| {
            groups::project_headers(vc)
        });
    });
    let c = ctx.clone();
    group.on_export_sessions(move || {
        export(&c, "sessions", |s| &s.sessions, |vc| {
            groups::session_headers(vc)
        });
    });
    let c = ctx.clone();
    ui.global::<BlocksData>().on_export(move || {
        export(&c, "blocks", |s| &s.blocks, blocks::headers);
    });
}

/// 「全部機器」＋伺服器上的機器；保留原本選取的機器。
fn set_machine_options(ctx: &Ctx, ui: &AppWindow, machines: &[String]) {
    let a = ui.global::<Analysis>();
    let current = selected_machine(ui);
    let mut options = vec![ctx.t("All machines", "全部機器")];
    options.extend(machines.iter().cloned());
    let index = current
        .and_then(|name| machines.iter().position(|m| *m == name))
        .map(|i| i as i32 + 1)
        .unwrap_or(0);
    a.set_machine_options(strings(options));
    a.set_machine_index(index);
}

fn selected_machine(ui: &AppWindow) -> Option<String> {
    let a = ui.global::<Analysis>();
    let index = a.get_machine_index();
    if index <= 0 {
        return None;
    }
    a.get_machine_options()
        .row_data(index as usize)
        .map(|s| s.to_string())
}

fn filter(ui: &AppWindow) -> AnalysisFilter {
    let a = ui.global::<Analysis>();
    let picked: Vec<Source> = [
        (a.get_claude(), Source::ClaudeCode),
        (a.get_codex(), Source::Codex),
        (a.get_antigravity(), Source::Antigravity),
    ]
    .into_iter()
    .filter_map(|(on, s)| on.then_some(s))
    .collect();
    AnalysisFilter {
        // 全選代表不篩選；全部取消時沿用全選（避免空白頁）。
        sources: if picked.len() == Source::ALL.len() {
            vec![]
        } else {
            picked
        },
        machines: selected_machine(ui).into_iter().collect(),
    }
}

fn query_for(ui: &AppWindow, page: Page, zh: bool) -> Option<AnalysisQuery> {
    Some(match page {
        Page::Overview => {
            let range = overview_range::current(ui);
            with_state(|s| s.overview_range = Some(range));
            overview_range::query(range)
        }
        Page::Reports => {
            let (granularity, range) = reports::current_range(ui, zh);
            AnalysisQuery::Periods { granularity, range }
        }
        Page::Projects => AnalysisQuery::Projects {
            range: groups::current_range(ui, zh),
        },
        Page::Sessions => AnalysisQuery::Sessions {
            range: groups::current_range(ui, zh),
        },
        Page::Blocks => AnalysisQuery::Blocks {
            source: blocks::source(ui.global::<BlocksData>().get_source_index()),
        },
        _ => return None,
    })
}

/// 重新查詢目前的分析頁（開啟頁面、變更篩選、連線後）。
pub fn load(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    if !ui.global::<StatusBar>().get_connected() {
        return;
    }
    let zh = ctx.zh();
    let page = ui.global::<Nav>().get_page();
    let Some(query) = query_for(&ui, page, zh) else {
        return;
    };
    let filter = filter(&ui);
    load_today(ctx, filter.clone());
    let seq = with_state(|s| {
        s.seq += 1;
        s.seq
    });
    ui.global::<Analysis>().set_loading(true);
    ctx.call_result(Request::Analyze { query, filter }, move |ctx, ui, result| {
        if with_state(|s| s.seq) != seq {
            return;
        }
        ui.global::<Analysis>().set_loading(false);
        match result {
            Ok(Response::Analysis {
                result,
                timezone,
                machines,
            }) => {
                set_machine_options(ctx, ui, &machines);
                show(ctx, ui, &result, &timezone);
            }
            Ok(_) => ctx.error(ctx.t(
                "Unexpected response from the server.",
                "伺服器回應的格式不符。",
            )),
            Err(e) => {
                ui.global::<Analysis>().set_note("".into());
                ctx.error(ctx.t(
                    &format!("Cannot load the analysis: {e} (the server may need an update)"),
                    &format!("無法載入分析資料：{e}（伺服器可能需要更新）"),
                ));
            }
        }
    });
}

fn view_context(ctx: &Ctx, timezone: &str) -> Vc {
    Vc {
        zh: ctx.zh(),
        tz: jiff::tz::TimeZone::get(timezone).unwrap_or(jiff::tz::TimeZone::UTC),
        now: jiff::Timestamp::now(),
    }
}

/// 今日用量列：和頁面一樣的篩選，另外查詢。失敗時只清空這一列，不另外顯示錯誤（頁面查詢會報）。
fn load_today(ctx: &Ctx, filter: AnalysisFilter) {
    let seq = with_state(|s| {
        s.today_seq += 1;
        s.today_seq
    });
    let request = Request::Analyze {
        query: today::query(),
        filter,
    };
    ctx.call_result(request, move |ctx, ui, result| {
        if with_state(|s| s.today_seq) != seq {
            return;
        }
        let usage = match result {
            Ok(Response::Analysis {
                result, timezone, ..
            }) => match *result {
                AnalysisResult::Overview { overview, .. } => {
                    today::to_ui(&overview, &view_context(ctx, &timezone))
                }
                _ => TodayUsage::default(),
            },
            _ => TodayUsage::default(),
        };
        ui.global::<Analysis>().set_today(usage);
    });
}

fn show(ctx: &Ctx, ui: &AppWindow, result: &AnalysisResult, timezone: &str) {
    let vc = view_context(ctx, timezone);
    let updated = format::local(vc.now, &vc.tz, "%H:%M:%S");
    ui.global::<Analysis>().set_note(
        vc.t(
            &format!("Server time zone {timezone} · updated {updated} · costs are estimates from public API prices"),
            &format!("伺服器時區 {timezone} · {updated} 更新 · 費用依公開 API 價格估算"),
        )
        .into(),
    );
    let mut stale_server = false;
    with_state(|s| match result {
        AnalysisResult::Overview { overview, active } => {
            let range = s.overview_range.unwrap_or(RangePreset::LastDays(30));
            stale_server = !overview::render(ui, &vc, overview, active.as_ref(), range);
        }
        AnalysisResult::Periods { report } => reports::render(ui, &vc, report, &mut s.report),
        AnalysisResult::Projects {
            projects,
            session_counts,
        } => groups::render_projects(ui, &vc, projects, session_counts, &mut s.projects),
        AnalysisResult::Sessions { sessions, total } => {
            groups::render_sessions(ui, &vc, sessions, *total, &mut s.sessions);
        }
        AnalysisResult::Blocks { report } => blocks::render(ui, &vc, report, &mut s.blocks),
    });
    if stale_server {
        ctx.error(ctx.t(
            "The server ignored the selected range and returned the last days instead. Update the server to use this range.",
            "伺服器沒有套用選取的範圍，顯示的是最近幾天的資料。請更新伺服器後再使用這個範圍。",
        ));
    }
}

/// 把目前的表格（含排序）存成 CSV。
fn export(
    ctx: &Ctx,
    name: &str,
    table: impl Fn(&State) -> &SortableTable,
    headers: impl Fn(&Vc) -> Vec<String>,
) {
    let vc = Vc {
        zh: ctx.zh(),
        tz: jiff::tz::TimeZone::UTC,
        now: jiff::Timestamp::now(),
    };
    let csv = STATE.with(|s| {
        let s = s.borrow();
        let t = table(&s);
        (!t.is_empty()).then(|| t.to_csv(&headers(&vc)))
    });
    let Some(csv) = csv else {
        ctx.error(ctx.t("Nothing to export yet.", "目前沒有資料可以匯出。"));
        return;
    };
    let file = format!(
        "whatplus-{name}-{}.csv",
        jiff::Zoned::now().strftime("%Y%m%d-%H%M%S")
    );
    let Some(path) = rfd::FileDialog::new()
        .set_file_name(&file)
        .add_filter("CSV", &["csv"])
        .save_file()
    else {
        return;
    };
    match std::fs::write(&path, csv) {
        Ok(()) => ctx.info(ctx.t(
            &format!("Exported to {}", path.display()),
            &format!("已匯出到 {}", path.display()),
        )),
        Err(e) => ctx.error(ctx.t(
            &format!("Cannot save {}: {e}", path.display()),
            &format!("無法儲存 {}：{e}", path.display()),
        )),
    }
}

/// 介面語言變更後更新選單文字（已連線時由 `refresh_all` 重新查詢）。
pub fn language_changed(ctx: &Ctx) {
    if let Some(ui) = ctx.ui.upgrade() {
        let zh = ctx.zh();
        reports::current_range(&ui, zh);
        groups::current_range(&ui, zh);
        overview_range::set_labels(&ui, zh);
        let machines: Vec<String> = ui
            .global::<Analysis>()
            .get_machine_options()
            .iter()
            .skip(1)
            .map(|s| s.to_string())
            .collect();
        set_machine_options(ctx, &ui, &machines);
    }
}
