//! 價格表內容：搜尋伺服器價格表中的模型並列出單價。畫面在「價格表」頁下方。

use slint::{ComponentHandle, ModelRc, VecModel};
use whatplus_proto::{ModelPrice, Request, Response};

use crate::ctx::Ctx;
use crate::{AppWindow, PriceListData, PriceRow};

pub fn init(ctx: &Ctx, ui: &AppWindow) {
    let ctx = ctx.clone();
    ui.global::<PriceListData>().on_search(move || search(&ctx));
}

/// 用目前的關鍵字重新搜尋（連線後、價格表更新後也會呼叫）。
pub fn search(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let query = ui.global::<PriceListData>().get_query().trim().to_string();
    ctx.call(Request::SearchPrices { query }, |ctx, ui, resp| {
        if let Response::PriceList { models, total } = resp {
            show(ctx, ui, &models, total);
        }
    });
}

fn show(ctx: &Ctx, ui: &AppWindow, models: &[ModelPrice], total: u64) {
    let d = ui.global::<PriceListData>();
    let rows: Vec<PriceRow> = models.iter().map(row).collect();
    d.set_rows(ModelRc::new(VecModel::from(rows)));
    d.set_summary(summary(ctx, models.len(), total).into());
}

fn row(m: &ModelPrice) -> PriceRow {
    let long = match (m.input_long, m.output_long) {
        (None, None) => "-".to_string(),
        (i, o) => format!("{} / {}", usd_opt(i), usd_opt(o)),
    };
    PriceRow {
        model: m.model.clone().into(),
        input: usd(m.input).into(),
        output: usd(m.output).into(),
        cache_write: usd(m.cache_write).into(),
        cache_read: usd(m.cache_read).into(),
        long: long.into(),
    }
}

fn summary(ctx: &Ctx, shown: usize, total: u64) -> String {
    let unit = ctx.t(
        "Prices are in US dollars per million tokens.",
        "單價為美元／每 100 萬 token。",
    );
    let count = if total == 0 {
        ctx.t("No models match.", "沒有符合的模型。")
    } else if (shown as u64) < total {
        ctx.t(
            &format!(
                "Showing the first {shown} of {total} models; type more to narrow the search."
            ),
            &format!("顯示前 {shown} 個，共 {total} 個模型；輸入更多關鍵字可縮小範圍。"),
        )
    } else {
        ctx.t(&format!("{total} models."), &format!("共 {total} 個模型。"))
    };
    format!("{count} {unit}")
}

fn usd_opt(v: Option<f64>) -> String {
    v.map(usd).unwrap_or_else(|| "-".into())
}

/// 美元金額：至少 2 位小數，最多 4 位（便宜模型的快取讀取常是 $0.0375 這種值）。
fn usd(v: f64) -> String {
    let s = format!("{v:.4}");
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let frac = frac.trim_end_matches('0');
    format!("${int}.{frac:0<2}")
}

#[cfg(test)]
mod tests {
    use super::usd;

    #[test]
    fn usd_keeps_two_to_four_decimals() {
        assert_eq!(usd(3.0), "$3.00");
        assert_eq!(usd(0.3), "$0.30");
        assert_eq!(usd(0.0375), "$0.0375");
        assert_eq!(usd(18.75), "$18.75");
        assert_eq!(usd(0.0), "$0.00");
    }
}
