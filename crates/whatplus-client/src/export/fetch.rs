//! 向伺服器取得匯出需要的資料，組成選取的工作表。

use std::sync::Arc;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use what_core::Source;
use what_query::{
    AnalysisFilter, AnalysisQuery, AnalysisResult, DetailRow, MAX_BLOCKS, RangePreset,
};
use whatplus_proto::{Request, Response};

use super::table::{Table, Value, col};
use super::{summary, views};
use crate::backend::Backend;

/// 計費區塊與 Session 只有伺服器算得出來；其餘由明細加總。順序就是工作表的順序。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Monthly,
    Daily,
    Projects,
    ProjectMonths,
    Models,
    Machines,
    Sessions,
    Blocks,
    Detail,
}

impl Section {
    pub const ALL: [Section; 9] = [
        Section::Monthly,
        Section::Daily,
        Section::Projects,
        Section::ProjectMonths,
        Section::Models,
        Section::Machines,
        Section::Sessions,
        Section::Blocks,
        Section::Detail,
    ];

    /// （英文, 中文）名稱。
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Section::Monthly => ("Monthly", "每月"),
            Section::Daily => ("Daily", "每日"),
            Section::Projects => ("Projects", "專案"),
            Section::ProjectMonths => ("Projects by month", "專案每月費用"),
            Section::Models => ("Models", "模型"),
            Section::Machines => ("Machines", "機器"),
            Section::Sessions => ("Sessions", "Session"),
            Section::Blocks => ("Billing blocks", "計費區塊"),
            Section::Detail => ("All details", "明細總表"),
        }
    }
}

pub struct Plan {
    pub range: RangePreset,
    pub filter: AnalysisFilter,
    pub sections: Vec<Section>,
    pub zh: bool,
}

/// 明細與計算用的條件。
pub struct Detail {
    pub rows: Vec<DetailRow>,
    pub timezone: String,
    pub today: Date,
}

/// 分次收齊明細。中途有新用量時總列數會變，從頭再收一次，避免漏列或重複。
pub async fn detail(backend: &Backend, plan: &Plan) -> Result<Detail, String> {
    const ATTEMPTS: usize = 3;
    for _ in 0..ATTEMPTS {
        let mut out: Vec<DetailRow> = Vec::new();
        let mut expected = None;
        loop {
            let req = Request::ExportDetail {
                range: plan.range,
                filter: plan.filter.clone(),
                offset: out.len() as u64,
            };
            let Response::ExportDetail {
                mut rows,
                total,
                timezone,
                today,
            } = backend.request(req).await?
            else {
                return Err("unexpected response from the server".into());
            };
            if *expected.get_or_insert(total) != total {
                break;
            }
            let received = rows.len();
            out.append(&mut rows);
            if out.len() as u64 >= total {
                return Ok(Detail {
                    rows: out,
                    timezone,
                    today,
                });
            }
            if received == 0 {
                break;
            }
        }
    }
    Err("the data kept changing while it was read; try again".into())
}

async fn analyze(
    backend: &Backend,
    plan: &Plan,
    query: AnalysisQuery,
) -> Result<AnalysisResult, String> {
    let req = Request::Analyze {
        query,
        filter: plan.filter.clone(),
    };
    match backend.request(req).await? {
        Response::Analysis { result, .. } => Ok(*result),
        _ => Err("unexpected response from the server".into()),
    }
}

/// 活頁簿的所有工作表，第一張是總結。
pub async fn workbook(backend: Arc<Backend>, plan: Plan) -> Result<Vec<Table>, String> {
    let data = detail(&backend, &plan).await?;
    let tz = TimeZone::get(&data.timezone).unwrap_or(TimeZone::UTC);
    let (since, until) = plan.range.bounds(data.today);
    let mut notes = Vec::new();
    let mut tables = Vec::new();
    for section in &plan.sections {
        let rows = &data.rows;
        tables.push(match section {
            Section::Monthly => summary::monthly(rows),
            Section::Daily => summary::daily(rows),
            Section::Projects => summary::projects(rows),
            Section::ProjectMonths => summary::project_months(rows),
            Section::Models => summary::models(rows),
            Section::Machines => summary::machines(rows),
            Section::Detail => summary::detail(rows),
            Section::Sessions => {
                let query = AnalysisQuery::Sessions { range: plan.range };
                let AnalysisResult::Sessions { sessions, total } =
                    analyze(&backend, &plan, query).await?
                else {
                    return Err("unexpected response from the server".into());
                };
                let n = sessions.len();
                if (n as u64) < total {
                    notes.push((
                        format!("Sessions lists only the latest {n} of {total}"),
                        format!("Session 只列出最近的 {n} 個，共有 {total} 個"),
                    ));
                }
                views::sessions(&sessions, &tz)
            }
            Section::Blocks => {
                let days = what_query::BLOCK_HISTORY_DAYS;
                notes.push((
                    format!(
                        "Billing blocks are picked by start time and cover the last {days} days, at most {MAX_BLOCKS} per tool"
                    ),
                    format!("計費區塊依開始時間列入，只有最近 {days} 天，每個工具最多 {MAX_BLOCKS} 個"),
                ));
                if !plan.filter.models.is_empty() || !plan.filter.projects.is_empty() {
                    notes.push((
                        "Billing blocks are calculated from the selected models and projects only"
                            .into(),
                        "計費區塊只用選取的模型與專案計算，時間可能與實際的區塊不同".into(),
                    ));
                }
                let mut all = Vec::new();
                for source in Source::ALL {
                    if !plan.filter.has_source(source) {
                        continue;
                    }
                    let query = AnalysisQuery::Blocks { source };
                    let AnalysisResult::Blocks { report } = analyze(&backend, &plan, query).await?
                    else {
                        return Err("unexpected response from the server".into());
                    };
                    all.extend(report.blocks.into_iter().map(|b| (source, b)));
                }
                // 伺服器的計費區塊沒有範圍，在這裡依開始日期篩選。
                all.retain(|(_, b)| {
                    let day = b.block.start.to_zoned(tz.clone()).date();
                    since.is_none_or(|s| day >= s) && until.is_none_or(|u| day <= u)
                });
                views::blocks(all.iter().map(|(s, b)| (*s, b)), &tz)
            }
        });
    }
    if data.rows.iter().any(|r| r.pricing_missing) {
        notes.push((
            "Some models have no price; their cost may be too low (see Price missing)".into(),
            "有些模型找不到價格，費用可能偏低（見「缺少價格」欄）".into(),
        ));
    }
    tables.insert(0, overview(&plan, &data, &tz, &notes));
    Ok(tables)
}

/// 總結：條件、合計、各工具小計與注意事項。
fn overview(plan: &Plan, data: &Detail, tz: &TimeZone, notes: &[(String, String)]) -> Table {
    let t = |en: &str, zh: &str| Value::text(if plan.zh { zh } else { en });
    let (since, until) = plan.range.bounds(data.today);
    let first = data.rows.iter().map(|r| r.date).min();
    let last = data.rows.iter().map(|r| r.date).max();
    let date = |d: Option<Date>| d.map(Value::Date).unwrap_or(Value::Empty);
    // 名稱很多時只寫數量，完整清單在各自的工作表。
    const MAX_LISTED: usize = 20;
    let list = |names: Vec<String>| {
        if names.is_empty() {
            t("All", "全部")
        } else if names.len() > MAX_LISTED {
            let n = names.len();
            t(&format!("{n} selected"), &format!("已選 {n} 個"))
        } else {
            Value::text(names.join(", "))
        }
    };
    let sum = summary::total(&data.rows);
    let mut rows = vec![
        vec![
            t("Range start", "範圍開始"),
            since
                .map(Value::Date)
                .unwrap_or_else(|| t("All time", "全部")),
        ],
        vec![t("Range end", "範圍結束"), date(until)],
        vec![t("First day with usage", "最早有用量的日期"), date(first)],
        vec![t("Last day with usage", "最後有用量的日期"), date(last)],
        vec![
            t("Tools", "工具"),
            list(plan.filter.sources.iter().map(|s| s.to_string()).collect()),
        ],
        vec![t("Machines", "機器"), list(plan.filter.machines.clone())],
        vec![t("Models", "模型"), list(plan.filter.models.clone())],
        vec![t("Projects", "專案"), list(plan.filter.projects.clone())],
        vec![t("Time zone", "時區"), Value::text(&data.timezone)],
        vec![
            t("Exported at", "匯出時間"),
            Value::local(jiff::Timestamp::now(), tz),
        ],
        vec![
            t("Total cost (USD)", "總費用（USD）"),
            Value::Usd(sum.cost_usd),
        ],
        vec![
            t("Total tokens", "總 Token"),
            Value::Int(sum.tokens.total()),
        ],
        vec![t("Requests", "請求"), Value::Int(sum.requests)],
    ];
    for source in Source::ALL {
        let cost: f64 = data
            .rows
            .iter()
            .filter(|r| r.source == source)
            .map(|r| r.totals.cost_usd)
            // 空的 `sum` 是 -0.0。
            .fold(0.0, |a, b| a + b);
        rows.push(vec![
            Value::text(format!("{} (USD)", source.display_name())),
            Value::Usd(cost),
        ]);
    }
    rows.push(vec![
        t("Note", "注意"),
        t(
            "Costs are estimates from public API prices",
            "費用依公開 API 價格估算",
        ),
    ]);
    rows.extend(
        notes
            .iter()
            .map(|(en, zh)| vec![t("Note", "注意"), t(en, zh)]),
    );
    Table {
        en: "Summary",
        zh: "總結",
        columns: vec![col("item", "Item", "項目"), col("value", "Value", "內容")],
        rows,
    }
}
