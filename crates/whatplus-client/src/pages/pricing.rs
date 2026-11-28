//! 價格表頁：顯示伺服器使用中的價格表、立即更新、每日自動更新設定。

use slint::{ComponentHandle, ModelRc, VecModel};
use whatplus_proto::{PricingSettings, PricingSource, PricingStatus, Request, Response};

use crate::ctx::Ctx;
use crate::{AppWindow, KeyValueRow, PricingData};

pub fn init(ctx: &Ctx, ui: &AppWindow) {
    let data = ui.global::<PricingData>();
    {
        let ctx = ctx.clone();
        data.on_refresh(move || refresh(&ctx));
    }
    {
        let ctx = ctx.clone();
        data.on_save(move || save(&ctx));
    }
    {
        let ctx = ctx.clone();
        data.on_update_now(move || {
            ctx.info(ctx.t("Downloading the price list…", "正在下載價格表…"));
            ctx.call(Request::UpdatePricing, |ctx, ui, resp| {
                if let Response::Pricing { status } = resp {
                    ctx.info(ctx.t(
                        "Price list updated; all costs were recalculated.",
                        "價格表已更新，所有費用已重新計算。",
                    ));
                    show(ctx, ui, &status);
                    super::price_list::search(ctx);
                }
            });
        });
    }
}

pub fn refresh(ctx: &Ctx) {
    ctx.call(Request::GetPricing, |ctx, ui, resp| {
        if let Response::Pricing { status } = resp {
            show(ctx, ui, &status);
        }
    });
}

fn save(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let d = ui.global::<PricingData>();
    let settings = PricingSettings {
        auto_update: d.get_auto_update(),
        hour: d.get_hour().clamp(0, 23) as u8,
        minute: d.get_minute().clamp(0, 59) as u8,
    };
    ctx.call(
        Request::SavePricingSettings { settings },
        |ctx, ui, resp| {
            if let Response::Pricing { status } = resp {
                ctx.info(ctx.t("Settings saved.", "設定已儲存。"));
                show(ctx, ui, &status);
            }
        },
    );
}

fn show(ctx: &Ctx, ui: &AppWindow, s: &PricingStatus) {
    let d = ui.global::<PricingData>();
    d.set_auto_update(s.settings.auto_update);
    d.set_hour(s.settings.hour as i32);
    d.set_minute(s.settings.minute as i32);
    d.set_legacy_records(s.legacy_records.min(i32::MAX as u64) as i32);
    let rows: Vec<KeyValueRow> = rows(ctx, s)
        .into_iter()
        .map(|(k, v)| KeyValueRow {
            key: k.into(),
            value: v.into(),
        })
        .collect();
    d.set_rows(ModelRc::new(VecModel::from(rows)));
}

fn rows(ctx: &Ctx, s: &PricingStatus) -> Vec<(String, String)> {
    let dash = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".into());
    let source = match s.source {
        PricingSource::Embedded => ctx.t(
            "Built-in (the version included with the server)",
            "內建（伺服器程式附帶的版本）",
        ),
        PricingSource::Downloaded => ctx.t("Downloaded", "已下載"),
    };
    let next = match &s.next_auto_update_at {
        Some(at) => at.clone(),
        None => ctx.t("Off", "關閉"),
    };
    let mut rows = vec![(ctx.t("Price list", "價格表"), source)];
    if s.source == PricingSource::Downloaded {
        rows.push((ctx.t("Downloaded at", "下載時間"), dash(&s.fetched_at)));
        rows.push((
            ctx.t("Models", "模型數"),
            s.models
                .map(|m| m.to_string())
                .unwrap_or_else(|| "-".into()),
        ));
    }
    rows.extend([
        (
            ctx.t("Last update attempt", "最近一次更新"),
            dash(&s.last_attempt_at),
        ),
        (ctx.t("Result", "結果"), dash(&s.last_result)),
        (ctx.t("Next automatic update", "下次自動更新"), next),
        (
            ctx.t("Priced by the server", "伺服器計價的紀錄"),
            s.priced_records.to_string(),
        ),
        (
            ctx.t("Priced by older agents", "舊版來源端計價的紀錄"),
            s.legacy_records.to_string(),
        ),
        (ctx.t("Server time zone", "伺服器時區"), s.timezone.clone()),
    ]);
    rows
}
