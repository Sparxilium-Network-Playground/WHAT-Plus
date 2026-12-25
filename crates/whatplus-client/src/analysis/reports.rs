//! 用量報表頁：每小時／日／週／月、範圍、費用或 token 圖表、可排序表格。

use slint::ComponentHandle;
use what_core::{Granularity, ModelUsage, PeriodSummary, UsageTotals};
use what_query::{AnalysisQuery, HourPeriod, HourlyReport, PeriodReport, RangePreset};

use super::common::{Vc, cost_card, model, split_by_source, strings, tooltip};
use super::table::{Cell, SortableTable};
use super::{chart, format};
use crate::{AppWindow, ReportData, StatCard};

/// 報表粒度：每小時報表，或日／週／月的期間報表。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Grain {
    Hourly,
    Period(Granularity),
}

/// 介面上的粒度索引：0 = 每小時、1 = 日、2 = 週、3 = 月。
pub fn grain(index: i32) -> Grain {
    match index {
        0 => Grain::Hourly,
        2 => Grain::Period(Granularity::Weekly),
        3 => Grain::Period(Granularity::Monthly),
        _ => Grain::Period(Granularity::Daily),
    }
}

/// 各粒度可選的範圍（英文、中文、範圍）。
pub fn range_options(g: Grain) -> Vec<(&'static str, &'static str, RangePreset)> {
    let today = jiff::Zoned::now().date();
    match g {
        Grain::Hourly => {
            let yesterday = today.yesterday().unwrap_or(today);
            vec![
                ("Today", "今天", RangePreset::LastDays(1)),
                (
                    "Yesterday",
                    "昨天",
                    RangePreset::Between {
                        since: yesterday,
                        until: yesterday,
                    },
                ),
                ("Last 3 days", "最近 3 天", RangePreset::LastDays(3)),
                ("Last 7 days", "最近 7 天", RangePreset::LastDays(7)),
            ]
        }
        Grain::Period(Granularity::Daily) => vec![
            ("Last 7 days", "最近 7 天", RangePreset::LastDays(7)),
            ("Last 30 days", "最近 30 天", RangePreset::LastDays(30)),
            ("This month", "本月", RangePreset::ThisMonth),
            ("Last month", "上個月", RangePreset::LastMonth),
            ("Last 60 days", "最近 60 天", RangePreset::LastDays(60)),
            ("Last 90 days", "最近 90 天", RangePreset::LastDays(90)),
            ("This year", "今年", RangePreset::this_year(today)),
            ("All time", "全部", RangePreset::All),
        ],
        Grain::Period(Granularity::Weekly) => vec![
            ("Last 4 weeks", "最近 4 週", RangePreset::LastDays(28)),
            ("Last 12 weeks", "最近 12 週", RangePreset::LastDays(84)),
            ("Last 26 weeks", "最近 26 週", RangePreset::LastDays(182)),
            ("Last 52 weeks", "最近 52 週", RangePreset::LastDays(364)),
            ("This year", "今年", RangePreset::this_year(today)),
            ("All time", "全部", RangePreset::All),
        ],
        Grain::Period(Granularity::Monthly) => vec![
            ("Last 3 months", "最近 3 個月", RangePreset::LastMonths(3)),
            ("Last 6 months", "最近 6 個月", RangePreset::LastMonths(6)),
            ("Last 12 months", "最近 12 個月", RangePreset::LastMonths(12)),
            ("This year", "今年", RangePreset::this_year(today)),
            ("All time", "全部", RangePreset::All),
        ],
    }
}

/// 切換粒度時的預設範圍索引。
pub fn default_range_index(g: Grain) -> i32 {
    match g {
        Grain::Hourly => 0,
        Grain::Period(Granularity::Daily | Granularity::Weekly) => 1,
        Grain::Period(Granularity::Monthly) => 2,
    }
}

/// 依目前的設定更新範圍選單，回傳要送給伺服器的查詢。
pub fn current_query(ui: &AppWindow, zh: bool) -> AnalysisQuery {
    let data = ui.global::<ReportData>();
    let g = grain(data.get_granularity());
    let options = range_options(g);
    let index = (data.get_range_index().max(0) as usize).min(options.len() - 1);
    data.set_range_options(strings(
        options
            .iter()
            .map(|(en, z, _)| if zh { z } else { en }.to_string()),
    ));
    data.set_range_index(index as i32);
    let range = options[index].2;
    match g {
        Grain::Hourly => AnalysisQuery::Hours { range },
        Grain::Period(granularity) => AnalysisQuery::Periods { granularity, range },
    }
}

fn unit(g: Grain, vc: &Vc) -> String {
    match g {
        Grain::Hourly => vc.t("hour", "小時"),
        Grain::Period(Granularity::Daily) => vc.t("day", "日"),
        Grain::Period(Granularity::Weekly) => vc.t("week", "週"),
        Grain::Period(Granularity::Monthly) => vc.t("month", "月"),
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

/// 圖表標籤：只有一天時寫「14」，跨天時寫「12/05 14」。
fn hour_label(h: &HourPeriod, single_day: bool) -> String {
    if single_day {
        format!("{:02}", h.hour)
    } else {
        format!("{} {:02}", h.date.strftime("%m/%d"), h.hour)
    }
}

fn hour_label_long(h: &HourPeriod, vc: &Vc) -> String {
    format!(
        "{} {:02}:00–{:02}:00",
        format::date_long(h.date, vc.zh),
        h.hour,
        h.hour + 1
    )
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

/// 期間報表與每小時報表共用的一列。
struct Row<'a> {
    short: String,
    long: String,
    /// 表格的期間欄。
    cell: String,
    /// 排序用的鍵（日期或日期＋小時）。
    key: String,
    totals: &'a UsageTotals,
    models: &'a [ModelUsage],
}

fn period_row<'a>(p: &'a PeriodSummary, g: Granularity, vc: &Vc) -> Row<'a> {
    Row {
        short: period_label(p, g, vc, false),
        long: period_label(p, g, vc, true),
        cell: period_label(p, g, vc, true),
        key: p.start.to_string(),
        totals: &p.totals,
        models: &p.models,
    }
}

fn hour_row<'a>(h: &'a HourPeriod, single_day: bool, vc: &Vc) -> Row<'a> {
    Row {
        short: hour_label(h, single_day),
        long: hour_label_long(h, vc),
        cell: format!("{} {:02}:00", h.date, h.hour),
        key: format!("{}T{:02}", h.date, h.hour),
        totals: &h.totals,
        models: &h.models,
    }
}

pub fn render(ui: &AppWindow, vc: &Vc, report: &PeriodReport, table: &mut SortableTable) {
    let g = report.granularity;
    let rows: Vec<Row> = report.rows.iter().map(|p| period_row(p, g, vc)).collect();
    let series: Vec<Row> = report.series.iter().map(|p| period_row(p, g, vc)).collect();
    draw(ui, vc, Grain::Period(g), &rows, &series, &report.totals, table);
}

pub fn render_hourly(ui: &AppWindow, vc: &Vc, report: &HourlyReport, table: &mut SortableTable) {
    let single_day = report.series.first().map(|h| h.date) == report.series.last().map(|h| h.date);
    let rows: Vec<Row> = report.rows.iter().map(|h| hour_row(h, single_day, vc)).collect();
    let series: Vec<Row> = report.series.iter().map(|h| hour_row(h, single_day, vc)).collect();
    draw(ui, vc, Grain::Hourly, &rows, &series, &report.totals, table);
}

fn draw(
    ui: &AppWindow,
    vc: &Vc,
    g: Grain,
    rows: &[Row],
    series: &[Row],
    totals: &UsageTotals,
    table: &mut SortableTable,
) {
    let data = ui.global::<ReportData>();
    let by_cost = data.get_metric() == 0;

    let periods_with_usage = rows.len().max(1) as f64;
    let peak = rows
        .iter()
        .max_by(|a, b| a.totals.cost_usd.total_cmp(&b.totals.cost_usd));
    let unit_name = unit(g, vc);
    let n = rows.len();
    data.set_cards(model(vec![
        cost_card(vc.t("Total cost", "總費用"), totals, vc),
        StatCard {
            title: vc.t("Total tokens", "總 Token").into(),
            value: format::tokens(totals.tokens.total()).into(),
            detail: format!(
                "{} {} · {} {}",
                vc.t("Input", "輸入"),
                format::tokens(totals.tokens.input),
                vc.t("Output", "輸出"),
                format::tokens(totals.tokens.output)
            )
            .into(),
        },
        StatCard {
            title: vc
                .t(&format!("Average per {unit_name}"), &format!("平均每{unit_name}"))
                .into(),
            value: format::usd(totals.cost_usd / periods_with_usage).into(),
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
            detail: peak.map(|p| p.long.clone()).unwrap_or_default().into(),
        },
    ]));

    let points = series
        .iter()
        .map(|p| {
            let parts = split_by_source(p.models);
            let values = if by_cost {
                parts.map(|t| t.cost_usd)
            } else {
                parts.map(|t| t.tokens.total() as f64)
            };
            chart::Point {
                label: p.short.clone(),
                values,
                tip: tooltip(&p.long, &parts, vc),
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
        rows.iter()
            .map(|p| {
                let t = &p.totals.tokens;
                vec![
                    Cell::keyed(p.cell.clone(), p.key.clone()),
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

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn grains_and_default_ranges() {
        assert_eq!(grain(0), Grain::Hourly);
        assert_eq!(grain(1), Grain::Period(Granularity::Daily));
        assert_eq!(grain(3), Grain::Period(Granularity::Monthly));
        assert_eq!(range_options(Grain::Hourly)[0].2, RangePreset::LastDays(1));
        assert_eq!(default_range_index(Grain::Hourly), 0);
    }

    #[test]
    fn hour_labels() {
        let h = HourPeriod {
            date: date(2026, 12, 5),
            hour: 9,
            totals: UsageTotals::default(),
            models: vec![],
        };
        assert_eq!(hour_label(&h, true), "09");
        assert_eq!(hour_label(&h, false), "12/05 09");
        let vc = Vc {
            zh: false,
            tz: jiff::tz::TimeZone::UTC,
            now: jiff::Timestamp::UNIX_EPOCH,
        };
        assert!(hour_label_long(&h, &vc).ends_with(" 09:00–10:00"));
    }
}
