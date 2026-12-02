//! 用量報表頁：日／週／月、範圍、費用或 token 圖表、可排序表格。

use slint::ComponentHandle;
use what_core::{Granularity, PeriodSummary};
use what_query::{PeriodReport, RangePreset};

use super::common::{Vc, cost_card, model, split_by_source, strings, tooltip};
use super::table::{Cell, SortableTable};
use super::{chart, format};
use crate::{AppWindow, ReportData, StatCard};

pub fn granularity(index: i32) -> Granularity {
    match index {
        1 => Granularity::Weekly,
        2 => Granularity::Monthly,
        _ => Granularity::Daily,
    }
}

/// 各粒度可選的範圍（英文、中文、範圍）。
pub fn range_options(g: Granularity) -> Vec<(&'static str, &'static str, RangePreset)> {
    match g {
        Granularity::Daily => vec![
            ("Last 7 days", "最近 7 天", RangePreset::LastDays(7)),
            ("Last 30 days", "最近 30 天", RangePreset::LastDays(30)),
            ("This month", "本月", RangePreset::ThisMonth),
            ("Last month", "上個月", RangePreset::LastMonth),
            ("Last 60 days", "最近 60 天", RangePreset::LastDays(60)),
            ("Last 90 days", "最近 90 天", RangePreset::LastDays(90)),
            ("All time", "全部", RangePreset::All),
        ],
        Granularity::Weekly => vec![
            ("Last 4 weeks", "最近 4 週", RangePreset::LastDays(28)),
            ("Last 12 weeks", "最近 12 週", RangePreset::LastDays(84)),
            ("Last 26 weeks", "最近 26 週", RangePreset::LastDays(182)),
            ("Last 52 weeks", "最近 52 週", RangePreset::LastDays(364)),
            ("All time", "全部", RangePreset::All),
        ],
        Granularity::Monthly => vec![
            ("Last 3 months", "最近 3 個月", RangePreset::LastMonths(3)),
            ("Last 6 months", "最近 6 個月", RangePreset::LastMonths(6)),
            ("Last 12 months", "最近 12 個月", RangePreset::LastMonths(12)),
            ("All time", "全部", RangePreset::All),
        ],
    }
}

/// 切換粒度時的預設範圍索引。
pub fn default_range_index(g: Granularity) -> i32 {
    match g {
        Granularity::Daily | Granularity::Weekly => 1,
        Granularity::Monthly => 2,
    }
}

/// 依目前的設定更新範圍選單，回傳選取的範圍。
pub fn current_range(ui: &AppWindow, zh: bool) -> (Granularity, RangePreset) {
    let data = ui.global::<ReportData>();
    let g = granularity(data.get_granularity());
    let options = range_options(g);
    let index = (data.get_range_index().max(0) as usize).min(options.len() - 1);
    data.set_range_options(strings(
        options
            .iter()
            .map(|(en, z, _)| if zh { z } else { en }.to_string()),
    ));
    data.set_range_index(index as i32);
    (g, options[index].2)
}

fn unit(g: Granularity, vc: &Vc) -> String {
    match g {
        Granularity::Daily => vc.t("day", "日"),
        Granularity::Weekly => vc.t("week", "週"),
        Granularity::Monthly => vc.t("month", "月"),
    }
}

pub fn period_label(p: &PeriodSummary, g: Granularity, vc: &Vc, long: bool) -> String {
    match (g, long) {
        (Granularity::Daily, false) | (Granularity::Weekly, false) => {
            p.start.strftime("%m/%d").to_string()
        }
        (Granularity::Daily, true) => format::date_long(p.start, vc.zh),
        (Granularity::Weekly, true) => {
            let d = p.start.strftime("%Y-%m-%d").to_string();
            vc.t(&format!("Week of {d}"), &format!("{d} 起的一週"))
        }
        (Granularity::Monthly, _) => p.start.strftime("%Y-%m").to_string(),
    }
}

pub fn headers(vc: &Vc) -> Vec<String> {
    [
        ("Period", "期間"),
        ("Models", "模型"),
        ("Input", "輸入"),
        ("Output", "輸出"),
        ("Cache write", "快取寫入"),
        ("Cache read", "快取讀取"),
        ("Total tokens", "總 Token"),
        ("Cost (USD)", "費用（USD）"),
    ]
    .iter()
    .map(|(en, zh)| vc.t(en, zh))
    .collect()
}

pub fn render(ui: &AppWindow, vc: &Vc, report: &PeriodReport, table: &mut SortableTable) {
    let data = ui.global::<ReportData>();
    let g = report.granularity;
    let by_cost = data.get_metric() == 0;

    let periods_with_usage = report.rows.len().max(1) as f64;
    let peak = report
        .rows
        .iter()
        .max_by(|a, b| a.totals.cost_usd.total_cmp(&b.totals.cost_usd));
    let unit_name = unit(g, vc);
    let n = report.rows.len();
    data.set_cards(model(vec![
        cost_card(vc.t("Total cost", "總費用"), &report.totals, vc),
        StatCard {
            title: vc.t("Total tokens", "總 Token").into(),
            value: format::tokens(report.totals.tokens.total()).into(),
            detail: format!(
                "{} {} · {} {}",
                vc.t("Input", "輸入"),
                format::tokens(report.totals.tokens.input),
                vc.t("Output", "輸出"),
                format::tokens(report.totals.tokens.output)
            )
            .into(),
        },
        StatCard {
            title: vc
                .t(&format!("Average per {unit_name}"), &format!("平均每{unit_name}"))
                .into(),
            value: format::usd(report.totals.cost_usd / periods_with_usage).into(),
            detail: vc
                .t(
                    &format!("{n} periods with usage"),
                    &format!("{n} 個期間有用量"),
                )
                .into(),
        },
        StatCard {
            title: vc
                .t(&format!("Peak {unit_name}"), &format!("最高{unit_name}"))
                .into(),
            value: peak
                .map(|p| format::usd(p.totals.cost_usd))
                .unwrap_or_default()
                .into(),
            detail: peak
                .map(|p| period_label(p, g, vc, true))
                .unwrap_or_default()
                .into(),
        },
    ]));

    let points = report
        .series
        .iter()
        .map(|p| {
            let parts = split_by_source(&p.models);
            let values = if by_cost {
                parts.map(|t| t.cost_usd)
            } else {
                parts.map(|t| t.tokens.total() as f64)
            };
            chart::Point {
                label: period_label(p, g, vc, false),
                values,
                tip: tooltip(&period_label(p, g, vc, true), &parts, vc),
            }
        })
        .collect();
    let chart = if by_cost {
        chart::build(points, format::usd)
    } else {
        chart::build(points, format::compact)
    };
    data.set_chart(chart.bars);
    data.set_y_labels(chart.y_labels);

    table.set_rows(
        report
            .rows
            .iter()
            .map(|p| {
                let t = &p.totals.tokens;
                vec![
                    Cell::keyed(period_label(p, g, vc, true), p.start.to_string()),
                    Cell::text(
                        p.models
                            .iter()
                            .map(|m| m.model.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                    Cell::num(format::int(t.input), t.input as f64),
                    Cell::num(format::int(t.output), t.output as f64),
                    Cell::num(format::int(t.cache_creation), t.cache_creation as f64),
                    Cell::num(format::int(t.cache_read), t.cache_read as f64),
                    Cell::num(format::int(t.total()), t.total() as f64),
                    Cell::num(format::usd_plain(p.totals.cost_usd), p.totals.cost_usd),
                ]
            })
            .collect(),
    );
    data.set_rows(table.model());
}
