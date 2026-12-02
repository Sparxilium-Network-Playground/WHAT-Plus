//! 總覽頁：今日／本週／本月／範圍統計、每日費用圖、模型排行、目前計費區塊。

use slint::ComponentHandle;
use what_query::{ActiveBlock as Active, Overview};

use super::common::{Vc, cost_card, model, split_by_source, tooltip};
use super::{blocks, chart, format, share};
use crate::{AppWindow, ModelShare, OverviewData};

/// 總覽的範圍（天）。
pub const RANGE_DAYS: u32 = 30;

pub fn render(ui: &AppWindow, vc: &Vc, out: &Overview, active: Option<&Active>) {
    let data = ui.global::<OverviewData>();
    data.set_cards(model(vec![
        cost_card(vc.t("Today", "今天"), &out.today, vc),
        cost_card(vc.t("This week", "本週"), &out.this_week, vc),
        cost_card(vc.t("This month", "本月"), &out.this_month, vc),
        cost_card(
            vc.t(
                &format!("Last {RANGE_DAYS} days"),
                &format!("最近 {RANGE_DAYS} 天"),
            ),
            &out.range,
            vc,
        ),
    ]));
    data.set_range_title(
        vc.t(
            &format!("Daily cost — last {RANGE_DAYS} days"),
            &format!("每日費用 — 最近 {RANGE_DAYS} 天"),
        )
        .into(),
    );

    let points = out
        .daily_series
        .iter()
        .map(|day| {
            let parts = split_by_source(&day.models);
            chart::Point {
                label: day.start.strftime("%m/%d").to_string(),
                values: parts.map(|t| t.cost_usd),
                tip: tooltip(&format::date_long(day.start, vc.zh), &parts, vc),
            }
        })
        .collect();
    let chart = chart::build(points, format::usd);
    data.set_chart(chart.bars);
    data.set_y_labels(chart.y_labels);

    let max_cost = out.models.first().map(|m| m.totals.cost_usd).unwrap_or(0.0);
    let models: Vec<ModelShare> = out
        .models
        .iter()
        .take(8)
        .map(|m| ModelShare {
            name: m.model.clone().into(),
            source: m.source.display_name().into(),
            cost: format::usd(m.totals.cost_usd).into(),
            tokens: format::tokens(m.totals.tokens.total()).into(),
            share: if max_cost > 0.0 {
                (m.totals.cost_usd / max_cost) as f32
            } else {
                0.0
            },
            source_index: m.source.index() as i32,
        })
        .collect();
    data.set_models(model(models));
    data.set_share_models(share::to_ui(share::by_model(&out.models, vc)));
    data.set_share_families(share::to_ui(share::by_family(&out.models, vc)));
    data.set_active_block(
        active
            .map(|a| blocks::active_block(&a.view, a.source, a.token_limit, vc))
            .unwrap_or_default(),
    );
}
