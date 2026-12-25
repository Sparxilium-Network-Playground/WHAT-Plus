//! 專案頁與 Session 頁。

use slint::ComponentHandle;
use what_core::{GroupSummary, UsageTotals};
use what_query::RangePreset;

use super::common::{Vc, sources_text, strings};
use super::format;
use super::table::{Cell, SortableTable};
use crate::{AppWindow, GroupData};

pub fn range_options() -> Vec<(&'static str, &'static str, RangePreset)> {
    let today = jiff::Zoned::now().date();
    vec![
        ("Last 7 days", "最近 7 天", RangePreset::LastDays(7)),
        ("Last 30 days", "最近 30 天", RangePreset::LastDays(30)),
        ("This month", "本月", RangePreset::ThisMonth),
        ("Last month", "上個月", RangePreset::LastMonth),
        ("Last 90 days", "最近 90 天", RangePreset::LastDays(90)),
        ("This year", "今年", RangePreset::this_year(today)),
        ("All time", "全部", RangePreset::All),
    ]
}

/// 依目前的設定更新範圍選單，回傳選取的範圍。
pub fn current_range(ui: &AppWindow, zh: bool) -> RangePreset {
    let data = ui.global::<GroupData>();
    let options = range_options();
    let index = (data.get_range_index().max(0) as usize).min(options.len() - 1);
    data.set_range_options(strings(
        options
            .iter()
            .map(|(en, z, _)| if zh { z } else { en }.to_string()),
    ));
    data.set_range_index(index as i32);
    options[index].2
}

fn totals(groups: &[GroupSummary]) -> UsageTotals {
    groups.iter().fold(UsageTotals::default(), |mut acc, g| {
        acc.merge(&g.totals);
        acc
    })
}

fn summary_tail(totals: &UsageTotals) -> String {
    format!(
        "{} · {} tokens",
        format::usd(totals.cost_usd),
        format::tokens(totals.tokens.total())
    )
}

pub fn project_headers(vc: &Vc) -> Vec<String> {
    [
        ("Project", "專案"),
        ("Sources", "來源"),
        ("Sessions", "Session"),
        ("Last activity", "最後活動"),
        ("Total tokens", "總 Token"),
        ("Cost (USD)", "費用（USD）"),
        ("Top model", "主要模型"),
    ]
    .iter()
    .map(|(en, zh)| vc.t(en, zh))
    .collect()
}

pub fn session_headers(vc: &Vc) -> Vec<String> {
    [
        ("Last activity", "最後活動"),
        ("Project", "專案"),
        ("Source", "來源"),
        ("Duration", "時長"),
        ("Requests", "請求"),
        ("Total tokens", "總 Token"),
        ("Cost (USD)", "費用（USD）"),
        ("Models", "模型"),
    ]
    .iter()
    .map(|(en, zh)| vc.t(en, zh))
    .collect()
}

pub fn render_projects(
    ui: &AppWindow,
    vc: &Vc,
    projects: &[GroupSummary],
    session_counts: &[u64],
    table: &mut SortableTable,
) {
    let data = ui.global::<GroupData>();
    table.set_rows(
        projects
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let sessions = session_counts.get(i).copied().unwrap_or(0);
                vec![
                    Cell::text(p.key.clone()),
                    Cell::text(sources_text(p.sources.iter().copied())),
                    Cell::num(sessions.to_string(), sessions as f64),
                    Cell::keyed(
                        format::date_time(p.last_activity, &vc.tz),
                        format!("{:020}", p.last_activity.as_second()),
                    ),
                    Cell::num(
                        format::int(p.totals.tokens.total()),
                        p.totals.tokens.total() as f64,
                    ),
                    Cell::num(format::usd_plain(p.totals.cost_usd), p.totals.cost_usd),
                    Cell::text(
                        p.models
                            .first()
                            .map(|m| m.model.clone())
                            .unwrap_or_default(),
                    ),
                ]
            })
            .collect(),
    );
    data.set_project_rows(table.model());
    let n = format::int(projects.len() as u64);
    let tail = summary_tail(&totals(projects));
    data.set_project_summary(
        vc.t(&format!("{n} projects · {tail}"), &format!("{n} 個專案 · {tail}"))
            .into(),
    );
}

pub fn render_sessions(
    ui: &AppWindow,
    vc: &Vc,
    sessions: &[GroupSummary],
    total: u64,
    table: &mut SortableTable,
) {
    let data = ui.global::<GroupData>();
    table.set_rows(
        sessions
            .iter()
            .map(|s| {
                let minutes = s.last_activity.duration_since(s.first_activity).as_secs() / 60;
                vec![
                    Cell::keyed(
                        format::date_time(s.last_activity, &vc.tz),
                        format!("{:020}", s.last_activity.as_second()),
                    ),
                    Cell::text(s.project.clone()),
                    Cell::text(sources_text(s.sources.iter().copied())),
                    Cell::num(format::minutes(vc.zh, minutes), minutes as f64),
                    Cell::num(format::int(s.totals.requests), s.totals.requests as f64),
                    Cell::num(
                        format::int(s.totals.tokens.total()),
                        s.totals.tokens.total() as f64,
                    ),
                    Cell::num(format::usd_plain(s.totals.cost_usd), s.totals.cost_usd),
                    Cell::text(
                        s.models
                            .iter()
                            .map(|m| m.model.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                ]
            })
            .collect(),
    );
    data.set_session_rows(table.model());
    let n = format::int(total);
    let tail = summary_tail(&totals(sessions));
    let mut text = vc.t(
        &format!("{n} sessions · {tail}"),
        &format!("{n} 個 Session · {tail}"),
    );
    if (sessions.len() as u64) < total {
        let shown = format::int(sessions.len() as u64);
        text.push_str(&vc.t(
            &format!(" (showing the latest {shown}; totals cover those shown)"),
            &format!("（只列出最近的 {shown} 個，金額為列出的部分）"),
        ));
    }
    data.set_session_summary(text.into());
}
