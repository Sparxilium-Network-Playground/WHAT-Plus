//! 由明細（每天 × 機器 × 工具 × 專案 × 模型）加總出總表的各個工作表。

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use what_core::{Source, UsageTotals};
use what_query::DetailRow;

use super::table::{Column, Table, Value, col, row, total_columns, total_values};

/// 一組列的加總。
#[derive(Default)]
struct Group {
    totals: UsageTotals,
    days: BTreeSet<Date>,
    tools: [UsageTotals; Source::ALL.len()],
    missing: bool,
}

impl Group {
    fn add(&mut self, r: &DetailRow) {
        self.totals.merge(&r.totals);
        self.days.insert(r.date);
        self.tools[r.source.index()].merge(&r.totals);
        self.missing |= r.pricing_missing;
    }

    fn day(d: Option<&Date>) -> Value {
        d.map(|d| Value::Date(*d)).unwrap_or(Value::Empty)
    }

    /// 使用天數、第一天、最後一天。
    fn day_values(&self) -> Vec<Value> {
        vec![
            Value::Int(self.days.len() as u64),
            Self::day(self.days.first()),
            Self::day(self.days.last()),
        ]
    }

    fn tool_costs(&self) -> Vec<Value> {
        self.tools.iter().map(|t| Value::Usd(t.cost_usd)).collect()
    }

    fn tool_names(&self) -> Value {
        let names: Vec<&str> = Source::ALL
            .iter()
            .filter(|s| self.tools[s.index()].requests > 0)
            .map(|s| s.display_name())
            .collect();
        Value::text(names.join(", "))
    }
}

fn group<'a, K: Ord>(
    rows: &'a [DetailRow],
    key: impl Fn(&'a DetailRow) -> K,
) -> BTreeMap<K, Group> {
    let mut out = BTreeMap::<K, Group>::new();
    for r in rows {
        out.entry(key(r)).or_default().add(r);
    }
    out
}

/// 費用由高到低。
fn by_cost<K>(groups: BTreeMap<K, Group>) -> Vec<(K, Group)> {
    let mut list: Vec<_> = groups.into_iter().collect();
    list.sort_by(|a, b| b.1.totals.cost_usd.total_cmp(&a.1.totals.cost_usd));
    list
}

fn day_columns() -> Vec<Column> {
    vec![
        col("active_days", "Active days", "使用天數"),
        col("first_day", "First day", "第一天"),
        col("last_day", "Last day", "最後一天"),
    ]
}

fn tool_cost_columns() -> Vec<Column> {
    Source::ALL
        .iter()
        .map(|s| {
            let name = s.display_name();
            col(
                &format!("{}_cost_usd", s.id().replace('-', "_")),
                &format!("{name} (USD)"),
                &format!("{name}（USD）"),
            )
        })
        .collect()
}

fn missing_column() -> Vec<Column> {
    vec![col("price_missing", "Price missing", "缺少價格")]
}

fn month(d: Date) -> String {
    d.strftime("%Y-%m").to_string()
}

pub fn total(rows: &[DetailRow]) -> UsageTotals {
    let mut out = UsageTotals::default();
    for r in rows {
        out.merge(&r.totals);
    }
    out
}

pub fn monthly(rows: &[DetailRow]) -> Table {
    Table {
        en: "Monthly",
        zh: "每月",
        columns: row([
            vec![
                col("month", "Month", "月份"),
                col("active_days", "Active days", "使用天數"),
            ],
            total_columns(),
            tool_cost_columns(),
        ]),
        rows: group(rows, |r| month(r.date))
            .into_iter()
            .map(|(m, g)| {
                row([
                    vec![Value::text(m), Value::Int(g.days.len() as u64)],
                    total_values(&g.totals),
                    g.tool_costs(),
                ])
            })
            .collect(),
    }
}

pub fn daily(rows: &[DetailRow]) -> Table {
    Table {
        en: "Daily",
        zh: "每日",
        columns: row([
            vec![col("date", "Date", "日期")],
            total_columns(),
            tool_cost_columns(),
        ]),
        rows: group(rows, |r| r.date)
            .into_iter()
            .map(|(d, g)| {
                row([
                    vec![Value::Date(d)],
                    total_values(&g.totals),
                    g.tool_costs(),
                ])
            })
            .collect(),
    }
}

pub fn projects(rows: &[DetailRow]) -> Table {
    Table {
        en: "Projects",
        zh: "專案",
        columns: row([
            vec![
                col("project", "Project", "專案"),
                col("tools", "Tools", "工具"),
            ],
            day_columns(),
            total_columns(),
            tool_cost_columns(),
        ]),
        rows: by_cost(group(rows, |r| r.project.as_str()))
            .into_iter()
            .map(|(p, g)| {
                row([
                    vec![Value::text(p), g.tool_names()],
                    g.day_values(),
                    total_values(&g.totals),
                    g.tool_costs(),
                ])
            })
            .collect(),
    }
}

/// 專案 × 月份的費用。
pub fn project_months(rows: &[DetailRow]) -> Table {
    let months: BTreeSet<String> = rows.iter().map(|r| month(r.date)).collect();
    let cells = group(rows, |r| (r.project.as_str(), month(r.date)));
    Table {
        en: "Projects by month",
        zh: "專案每月費用",
        columns: row([
            vec![
                col("project", "Project", "專案"),
                col("cost_usd", "Total (USD)", "合計（USD）"),
            ],
            months.iter().map(|m| col(m, m, m)).collect(),
        ]),
        rows: by_cost(group(rows, |r| r.project.as_str()))
            .into_iter()
            .map(|(p, g)| {
                row([
                    vec![Value::text(p), Value::Usd(g.totals.cost_usd)],
                    months
                        .iter()
                        .map(|m| {
                            cells
                                .get(&(p, m.clone()))
                                .map(|g| Value::Usd(g.totals.cost_usd))
                                .unwrap_or(Value::Empty)
                        })
                        .collect(),
                ])
            })
            .collect(),
    }
}

pub fn models(rows: &[DetailRow]) -> Table {
    Table {
        en: "Models",
        zh: "模型",
        columns: row([
            vec![col("tool", "Tool", "工具"), col("model", "Model", "模型")],
            day_columns(),
            total_columns(),
            missing_column(),
        ]),
        rows: by_cost(group(rows, |r| (r.source, r.model.as_str())))
            .into_iter()
            .map(|((s, m), g)| {
                row([
                    vec![Value::text(s.display_name()), Value::text(m)],
                    g.day_values(),
                    total_values(&g.totals),
                    vec![Value::flag(g.missing)],
                ])
            })
            .collect(),
    }
}

pub fn machines(rows: &[DetailRow]) -> Table {
    Table {
        en: "Machines",
        zh: "機器",
        columns: row([
            vec![col("machine", "Machine", "機器")],
            day_columns(),
            total_columns(),
            tool_cost_columns(),
        ]),
        rows: by_cost(group(rows, |r| r.machine.as_str()))
            .into_iter()
            .map(|(m, g)| {
                row([
                    vec![Value::text(m)],
                    g.day_values(),
                    total_values(&g.totals),
                    g.tool_costs(),
                ])
            })
            .collect(),
    }
}

/// 明細總表：每列都有日期、機器、工具、專案、模型，可以自行篩選或做樞紐分析。
pub fn detail(rows: &[DetailRow]) -> Table {
    Table {
        en: "All details",
        zh: "明細總表",
        columns: row([
            vec![
                col("date", "Date", "日期"),
                col("month", "Month", "月份"),
                col("machine", "Machine", "機器"),
                col("tool", "Tool", "工具"),
                col("project", "Project", "專案"),
                col("model", "Model", "模型"),
            ],
            total_columns(),
            missing_column(),
        ]),
        rows: rows
            .iter()
            .map(|r| {
                row([
                    vec![
                        Value::Date(r.date),
                        Value::text(month(r.date)),
                        Value::text(&r.machine),
                        Value::text(r.source.display_name()),
                        Value::text(&r.project),
                        Value::text(&r.model),
                    ],
                    total_values(&r.totals),
                    vec![Value::flag(r.pricing_missing)],
                ])
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn r(d: Date, machine: &str, source: Source, project: &str, cost: f64) -> DetailRow {
        DetailRow {
            date: d,
            machine: machine.into(),
            source,
            project: project.into(),
            model: "m".into(),
            totals: UsageTotals {
                cost_usd: cost,
                requests: 1,
                ..Default::default()
            },
            pricing_missing: false,
        }
    }

    #[test]
    fn every_sheet_adds_up_to_the_same_total() {
        let rows = [
            r(date(2026, 11, 30), "pc", Source::Codex, "a", 1.0),
            r(date(2026, 12, 1), "pc", Source::ClaudeCode, "b", 2.0),
            r(date(2026, 12, 1), "nas", Source::ClaudeCode, "a", 4.0),
        ];
        for t in [
            monthly(&rows),
            daily(&rows),
            projects(&rows),
            project_months(&rows),
            models(&rows),
            machines(&rows),
            detail(&rows),
        ] {
            let c = t.columns.iter().position(|c| c.id == "cost_usd").unwrap();
            let sum: f64 = t
                .rows
                .iter()
                .map(|r| match r[c] {
                    Value::Usd(v) => v,
                    _ => panic!("{}", t.en),
                })
                .sum();
            assert_eq!(sum, 7.0, "{}", t.en);
            assert!(
                t.rows.iter().all(|r| r.len() == t.columns.len()),
                "{}",
                t.en
            );
        }
        assert_eq!(total(&rows).cost_usd, 7.0);

        // 費用高的專案在前；沒有用量的月份留空。
        let t = project_months(&rows);
        assert_eq!(t.columns[2].id, "2026-11");
        assert_eq!(
            t.rows[0],
            [
                Value::text("a"),
                Value::Usd(5.0),
                Value::Usd(1.0),
                Value::Usd(4.0)
            ]
        );
        assert_eq!(t.rows[1][2], Value::Empty);
    }
}
