//! 「匯出」頁：選範圍、格式與內容，存成 Excel 總表或 CSV 明細。

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use what_query::RangePreset;

use super::fetch::{self, Plan, Section};
use super::{file, summary, to_csv, xlsx};
use crate::convert::{date_from_ui, date_to_ui, ordered_dates};
use crate::ctx::Ctx;
use crate::{AppWindow, CheckItem, ExportData, analysis};

/// 自訂範圍最多的天數（伺服器的上限）。
const MAX_DAYS: i64 = 3660;
/// 預設「今年」。
const DEFAULT_RANGE: i32 = 4;

/// （英文, 中文, 範圍）；最後一個 `None` 是自訂。
fn ranges() -> [(&'static str, &'static str, Option<RangePreset>); 8] {
    let today = jiff::Zoned::now().date();
    let this_year = today.first_of_year();
    let until = this_year.yesterday().unwrap_or(this_year);
    let last_year = RangePreset::Between {
        since: until.first_of_year(),
        until,
    };
    [
        (
            "Last 30 days",
            "最近 30 天",
            Some(RangePreset::LastDays(30)),
        ),
        (
            "Last 90 days",
            "最近 90 天",
            Some(RangePreset::LastDays(90)),
        ),
        ("This month", "本月", Some(RangePreset::ThisMonth)),
        ("Last month", "上個月", Some(RangePreset::LastMonth)),
        ("This year", "今年", Some(RangePreset::this_year(today))),
        ("Last year", "去年", Some(last_year)),
        ("All time", "全部", Some(RangePreset::All)),
        ("Custom", "自訂", None),
    ]
}

pub fn init(ctx: &Ctx, ui: &AppWindow) {
    let data = ui.global::<ExportData>();
    let today = jiff::Zoned::now().date();
    data.set_custom_since(date_to_ui(today.first_of_year()));
    data.set_custom_until(date_to_ui(today));
    data.set_range_index(DEFAULT_RANGE);
    language_changed(ctx);
    let ctx = ctx.clone();
    data.on_export(move || start(&ctx));
}

/// 更新選項文字，保留已勾選的內容。
pub fn language_changed(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let data = ui.global::<ExportData>();
    let options: Vec<SharedString> = ranges()
        .iter()
        .map(|(en, zh, _)| ctx.t(en, zh).into())
        .collect();
    data.set_range_options(ModelRc::new(VecModel::from(options)));
    let old = data.get_sections();
    let items: Vec<CheckItem> = Section::ALL
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (en, zh) = s.label();
            CheckItem {
                id: i as i32,
                label: ctx.t(en, zh).into(),
                checked: old.row_data(i).is_none_or(|item| item.checked),
                ..Default::default()
            }
        })
        .collect();
    data.set_sections(ModelRc::new(VecModel::from(items)));
}

fn range(data: &ExportData) -> RangePreset {
    let all = ranges();
    let index = (data.get_range_index().max(0) as usize).min(all.len() - 1);
    all[index].2.unwrap_or_else(|| {
        let today = jiff::Zoned::now().date();
        let (since, until) = ordered_dates(
            date_from_ui(&data.get_custom_since()).unwrap_or(today),
            date_from_ui(&data.get_custom_until()).unwrap_or(today),
            MAX_DAYS,
        );
        RangePreset::Between { since, until }
    })
}

fn start(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let data = ui.global::<ExportData>();
    if data.get_working() {
        return;
    }
    let excel = data.get_format_index() == 0;
    let sections: Vec<Section> = data
        .get_sections()
        .iter()
        .zip(Section::ALL)
        .filter_map(|(item, s)| item.checked.then_some(s))
        .collect();
    let plan = Plan {
        range: range(&data),
        filter: analysis::filter(&ui),
        sections,
        zh: ctx.zh(),
    };
    let (kind, extension) = if excel {
        ("Excel", "xlsx")
    } else {
        ("CSV", "csv")
    };
    let name = format!(
        "whatplus-{}-{}.{extension}",
        if excel { "report" } else { "details" },
        analysis::range_name(plan.range, jiff::Zoned::now().date())
    );
    let Some(path) = file::ask(&ui, &name, kind, extension) else {
        return;
    };
    data.set_working(true);
    let backend = ctx.backend.clone();
    let target = path.clone();
    let work = async move {
        let zh = plan.zh;
        let tables = if excel {
            fetch::workbook(backend, plan).await?
        } else {
            vec![summary::detail(&fetch::detail(&backend, &plan).await?.rows)]
        };
        // 產生大檔案需要一些時間，不要占用網路用的執行緒。
        tokio::task::spawn_blocking(move || {
            let bytes = if excel {
                xlsx::to_xlsx(&tables, zh).map_err(|e| format!("{e:#}"))?
            } else {
                to_csv(&tables[0]).into_bytes()
            };
            Ok(std::fs::write(&target, bytes))
        })
        .await
        .map_err(|e| e.to_string())?
    };
    let ctx2 = ctx.clone();
    ctx.backend
        .spawn(work, move |result: Result<std::io::Result<()>, String>| {
            if let Some(ui) = ctx2.ui.upgrade() {
                ui.global::<ExportData>().set_working(false);
            }
            match result {
                Ok(saved) => file::report(&ctx2, &path, saved),
                Err(e) => {
                    ctx2.error(ctx2.t(&format!("Cannot export: {e}"), &format!("無法匯出：{e}")))
                }
            }
        });
}
