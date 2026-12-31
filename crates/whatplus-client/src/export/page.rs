//! 「匯出」頁：選範圍、格式、工作表與篩選，存成 Excel 總表或 CSV 明細。

use std::cell::RefCell;
use std::path::PathBuf;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use what_query::RangePreset;
use whatplus_proto::{Request, Response};

use super::choices::{Choices, Facet};
use super::fetch::{self, Plan, Section};
use super::{file, summary, to_csv, xlsx};
use crate::analysis::{self, format};
use crate::convert::{date_from_ui, date_to_ui, ordered_dates};
use crate::ctx::Ctx;
use crate::{AppWindow, CheckItem, ExportData, ExportFilterItem};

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
    let c = ctx.clone();
    data.on_export(move || start(&c));
    let c = ctx.clone();
    data.on_load(move || load(&c));
    let c = ctx.clone();
    data.on_refresh(move || render(&c));
    let c = ctx.clone();
    data.on_toggle(move |name| edit(&c, |s, facet, _| s.toggle(facet, &name)));
    let c = ctx.clone();
    data.on_only(move |name| edit(&c, |s, facet, _| s.only(facet, &name)));
    let c = ctx.clone();
    data.on_check_all(move |on| edit(&c, |s, facet, query| s.set_shown(facet, query, on)));
    let c = ctx.clone();
    data.on_reset(move || edit(&c, |s, _, _| s.reset()));
    let c = ctx.clone();
    data.on_open_folder(move || {
        let path = STATE.with_borrow(|s| s.saved.clone());
        if let Some(Err(e)) = path.map(|p| file::show_in_folder(&p)) {
            c.error(c.t(
                &format!("Cannot open the folder: {e}"),
                &format!("無法開啟資料夾：{e}"),
            ));
        }
    });
}

/// 只在 UI 執行緒使用。
#[derive(Default)]
struct State {
    seq: u64,
    choices: Choices,
    saved: Option<PathBuf>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// 向伺服器取得範圍內的篩選選項；較舊的回應直接丟棄。
fn load(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let data = ui.global::<ExportData>();
    let seq = STATE.with_borrow_mut(|s| {
        s.seq += 1;
        s.choices.set_rows(Vec::new(), 0);
        s.seq
    });
    data.set_loading(true);
    data.set_note("".into());
    render(ctx);
    let request = Request::ExportChoices {
        range: range(&data),
    };
    ctx.call_quiet(request, move |ctx, ui, result| {
        if STATE.with_borrow(|s| s.seq) != seq {
            return;
        }
        let data = ui.global::<ExportData>();
        data.set_loading(false);
        match result {
            Ok(Response::ExportChoices { rows, total }) => {
                STATE.with_borrow_mut(|s| s.choices.set_rows(rows, total));
            }
            Ok(_) => data.set_note("unexpected response from the server".into()),
            Err(e) if e.contains("unsupported request") => data.set_note(
                ctx.t(
                    "Update the server to use this page.",
                    "請先更新伺服器才能使用這一頁。",
                )
                .into(),
            ),
            Err(e) => data.set_note(e.into()),
        }
        render(ctx);
    });
}

fn edit(ctx: &Ctx, change: impl FnOnce(&mut Choices, Facet, &str)) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let data = ui.global::<ExportData>();
    let facet = Facet::from_index(data.get_facet_index());
    let query = data.get_search();
    STATE.with_borrow_mut(|s| change(&mut s.choices, facet, &query));
    render(ctx);
}

/// 重畫篩選清單與符合的用量。
fn render(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let data = ui.global::<ExportData>();
    let facet = Facet::from_index(data.get_facet_index());
    let query = data.get_search();
    STATE.with_borrow(|s| {
        let c = &s.choices;
        let facets: Vec<SharedString> = Facet::ALL
            .iter()
            .map(|f| {
                let (en, zh) = f.label();
                let label = ctx.t(en, zh);
                // 有篩選的條件加一個點；完整數量放在搜尋欄，避免分頁變寬。
                match c.counts(*f) {
                    (on, all) if on < all => format!("{label} •").into(),
                    _ => label.into(),
                }
            })
            .collect();
        let (on, all) = c.counts(facet);
        let hint = if all == 0 {
            ctx.t("Search", "搜尋")
        } else {
            ctx.t(
                &format!("Search ({on} of {all} selected)"),
                &format!("搜尋（已選 {on}/{all}）"),
            )
        };
        data.set_search_hint(hint.into());
        data.set_facets(ModelRc::new(VecModel::from(facets)));
        let items: Vec<ExportFilterItem> = c
            .items(facet, &query)
            .into_iter()
            .map(|i| ExportFilterItem {
                label: facet.display(&i.name).into(),
                name: i.name.into(),
                cost: format::usd(i.cost_usd).into(),
                checked: i.checked,
            })
            .collect();
        update_items(&data, items);
        let (cost, requests) = c.matched();
        let (cost, n) = (format::usd(cost), format::int(requests));
        data.set_has_match(requests > 0);
        data.set_filtered(c.is_filtered());
        data.set_matched(
            ctx.t(
                &format!("{cost} · {n} requests"),
                &format!("{cost} · {n} 個請求"),
            )
            .into(),
        );
        if c.truncated() {
            data.set_note(
                ctx.t(
                    "Too many combinations; only those with the highest cost are listed.",
                    "組合太多，只列出費用最高的部分。",
                )
                .into(),
            );
        }
    });
}

/// 項目相同時只更新內容，保留清單的捲動位置與鍵盤焦點。
fn update_items(data: &ExportData, items: Vec<ExportFilterItem>) {
    let old = data.get_items();
    let same =
        old.row_count() == items.len() && old.iter().zip(&items).all(|(a, b)| a.name == b.name);
    if !same {
        data.set_items(ModelRc::new(VecModel::from(items)));
        return;
    }
    for (i, item) in items.into_iter().enumerate() {
        if old.row_data(i).as_ref() != Some(&item) {
            old.set_row_data(i, item);
        }
    }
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
    render(ctx);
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
        filter: STATE.with_borrow(|s| s.choices.filter()),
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
                Ok(saved) => {
                    if saved.is_ok()
                        && let Some(ui) = ctx2.ui.upgrade()
                    {
                        STATE.with_borrow_mut(|s| s.saved = Some(path.clone()));
                        ui.global::<ExportData>().set_has_saved(true);
                    }
                    file::report(&ctx2, &path, saved)
                }
                Err(e) => {
                    ctx2.error(ctx2.t(&format!("Cannot export: {e}"), &format!("無法匯出：{e}")))
                }
            }
        });
}
