//! 分析面板：向伺服器查詢（伺服器依來源與機器篩選並計算），再把結果畫到各頁。
//!
//! 狀態（表格排序、最後一次的查詢編號）只在 UI 執行緒使用，放在 thread-local。

mod blocks;
mod chart;
mod common;
mod exports;
mod format;
mod groups;
mod overview;
mod overview_range;
mod reports;
mod share;
mod table;

use std::cell::RefCell;

use slint::{ComponentHandle, Model};
use what_core::Source;
use what_query::{AnalysisFilter, AnalysisQuery, AnalysisResult, RangePreset};
use whatplus_proto::{Request, Response};

use crate::ctx::Ctx;
use crate::{Analysis, AppWindow, BlocksData, GroupData, Nav, Page, ReportData, StatusBar};
use common::{Vc, strings};
pub use exports::range_name;
use exports::{Loaded, Slot};
use table::SortableTable;

#[derive(Default)]
struct State {
    report: SortableTable,
    projects: SortableTable,
    sessions: SortableTable,
    blocks: SortableTable,
    /// 每次查詢加一；較舊的回應（使用者已經換頁或改篩選）直接丟棄。
    seq: u64,
    /// 最近一次總覽查詢的範圍。
    overview_range: Option<RangePreset>,
    /// 各表格目前的查詢結果，供匯出使用；重新查詢時先清掉。
    loaded: [Option<Loaded>; Slot::COUNT],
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
    reports::current_query(ui, zh);
    groups::current_range(ui, zh);
    overview_range::init(ui, zh);

    let c = ctx.clone();
    ui.global::<Analysis>().on_load(move || load(&c));

    let report = ui.global::<ReportData>();
    let w = ui.as_weak();
    report.on_granularity_changed(move || {
        if let Some(ui) = w.upgrade() {
            let d = ui.global::<ReportData>();
            d.set_range_index(reports::default_range_index(reports::grain(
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
        exports::csv(&c, Slot::Report);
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
        exports::csv(&c, Slot::Projects);
    });
    let c = ctx.clone();
    group.on_export_sessions(move || {
        exports::csv(&c, Slot::Sessions);
    });
    let c = ctx.clone();
    ui.global::<BlocksData>().on_export(move || {
        exports::csv(&c, Slot::Blocks);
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

/// 目前的機器與工具篩選（匯出頁也使用）。
pub fn filter(ui: &AppWindow) -> AnalysisFilter {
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
        Page::Reports => reports::current_query(ui, zh),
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
    if page == Page::Exports {
        // 這一頁不查詢，只需要機器選單。
        let machines = ctx.cache().machines.clone();
        set_machine_options(ctx, &ui, &machines);
        return;
    }
    let Some(query) = query_for(&ui, page, zh) else {
        return;
    };
    let filter = filter(&ui);
    let slot = Slot::of(&query);
    let seq = with_state(|s| {
        s.seq += 1;
        if let Some(slot) = slot {
            s.loaded[slot as usize] = None;
        }
        s.seq
    });
    ui.global::<Analysis>().set_loading(true);
    let request = Request::Analyze {
        query: query.clone(),
        filter,
    };
    ctx.call_result(request, move |ctx, ui, result| {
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
                if let Some(slot) = slot {
                    let loaded = Loaded::new(query, *result, &timezone);
                    with_state(|s| s.loaded[slot as usize] = Some(loaded));
                }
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

fn show(ctx: &Ctx, ui: &AppWindow, result: &AnalysisResult, timezone: &str) {
    let vc = Vc {
        zh: ctx.zh(),
        tz: jiff::tz::TimeZone::get(timezone).unwrap_or(jiff::tz::TimeZone::UTC),
        now: jiff::Timestamp::now(),
    };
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
        AnalysisResult::Hours { report } => {
            reports::render_hourly(ui, &vc, report, &mut s.report);
        }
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
            "The server is older and did not apply the selected range or the hourly chart. Update the server to use this range.",
            "伺服器版本較舊，沒有套用選取的範圍或每小時圖表。請更新伺服器後再使用這個範圍。",
        ));
    }
}

/// 介面語言變更後更新選單文字（已連線時由 `refresh_all` 重新查詢）。
pub fn language_changed(ctx: &Ctx) {
    if let Some(ui) = ctx.ui.upgrade() {
        let zh = ctx.zh();
        reports::current_query(&ui, zh);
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
