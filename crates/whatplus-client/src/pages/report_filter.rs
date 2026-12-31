//! 報告篩選（工具、機器），手動推送與排程共用。全部勾選或全部不勾都代表不限（之後新增的機器也會包含）。

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use what_core::Source;
use what_query::AnalysisFilter;
use whatplus_proto::{Request, Response, Role};

use crate::ctx::Ctx;
use crate::{AppWindow, CheckItem, PushData, ScheduleData};

pub fn sources_ui(filter: &AnalysisFilter) -> ModelRc<CheckItem> {
    let items: Vec<CheckItem> = Source::ALL
        .iter()
        .enumerate()
        .map(|(i, s)| CheckItem {
            id: i as i32,
            label: s.display_name().into(),
            checked: filter.has_source(*s),
            ..Default::default()
        })
        .collect();
    ModelRc::new(VecModel::from(items))
}

/// 已知的機器，加上篩選中已經不存在的機器（保留，不會被默默拿掉）。
pub fn machines_ui(known: &[String], filter: &AnalysisFilter) -> ModelRc<CheckItem> {
    let mut names: Vec<&String> = known.iter().collect();
    names.extend(filter.machines.iter().filter(|m| !known.contains(m)));
    let items: Vec<CheckItem> = names
        .into_iter()
        .enumerate()
        .map(|(i, name)| CheckItem {
            id: i as i32,
            label: SharedString::from(name.as_str()),
            checked: filter.has_machine(name),
            ..Default::default()
        })
        .collect();
    ModelRc::new(VecModel::from(items))
}

pub fn from_ui(sources: &ModelRc<CheckItem>, machines: &ModelRc<CheckItem>) -> AnalysisFilter {
    let picked = |model: &ModelRc<CheckItem>| -> Vec<CheckItem> {
        let all: Vec<CheckItem> = model.iter().collect();
        let checked: Vec<CheckItem> = all.iter().filter(|c| c.checked).cloned().collect();
        if checked.len() == all.len() {
            Vec::new()
        } else {
            checked
        }
    };
    AnalysisFilter {
        sources: picked(sources)
            .iter()
            .filter_map(|c| Source::ALL.get(c.id as usize).copied())
            .collect(),
        machines: picked(machines)
            .iter()
            .map(|c| c.label.to_string())
            .collect(),
        ..Default::default()
    }
}

/// 一行摘要，例如「全部工具 · desktop、laptop」。
pub fn summary(ctx: &Ctx, sources: &ModelRc<CheckItem>, machines: &ModelRc<CheckItem>) -> String {
    let filter = from_ui(sources, machines);
    let sep = ctx.t(", ", "、");
    let tools: Vec<&str> = filter.sources.iter().map(|s| s.display_name()).collect();
    let tools = if tools.is_empty() {
        ctx.t("All tools", "全部工具")
    } else {
        tools.join(&sep)
    };
    let machines = if filter.machines.is_empty() {
        ctx.t("All machines", "全部機器")
    } else {
        filter.machines.join(&sep)
    };
    format!("{tools} · {machines}")
}

/// 重新讀取來源機器清單，保留兩頁目前的勾選。
pub fn refresh_machines(ctx: &Ctx) {
    ctx.call(Request::ListKeys, |ctx, ui, resp| {
        let Response::Keys { keys } = resp else {
            return;
        };
        ctx.cache().machines = keys
            .into_iter()
            .filter(|k| k.role == Role::Agent)
            .map(|k| k.name)
            .collect();
        update(ctx, ui);
    });
}

fn update(ctx: &Ctx, ui: &AppWindow) {
    let known = ctx.cache().machines.clone();
    let p = ui.global::<PushData>();
    let f = from_ui(&p.get_filter_sources(), &p.get_filter_machines());
    p.set_filter_machines(machines_ui(&known, &f));
    let s = ui.global::<ScheduleData>();
    let f = from_ui(&s.get_filter_sources(), &s.get_filter_machines());
    s.set_filter_machines(machines_ui(&known, &f));
    super::push::update_labels(ctx, ui);
    super::schedules::update_labels(ctx, ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_or_none_checked_means_no_filter() {
        let known = vec!["a".to_string(), "b".to_string()];
        let all = AnalysisFilter::default();
        let f = from_ui(&sources_ui(&all), &machines_ui(&known, &all));
        assert!(f.is_all());

        let some = AnalysisFilter {
            sources: vec![Source::Codex],
            machines: vec!["b".into(), "gone".into()],
            ..Default::default()
        };
        let machines = machines_ui(&known, &some);
        assert_eq!(machines.row_count(), 3);
        let f = from_ui(&sources_ui(&some), &machines);
        assert_eq!(f, some);
    }
}
