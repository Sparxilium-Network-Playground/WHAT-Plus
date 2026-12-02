//! 計費區塊頁與「目前區塊」卡片。

use slint::ComponentHandle;
use what_core::Source;
use what_query::{BlockView, BlocksReport};

use super::common::Vc;
use super::table::{Cell, SortableTable};
use super::{chart, format};
use crate::{ActiveBlock, AppWindow, BlocksData};

/// 區塊頁的來源切換（順序同 [`Source::ALL`]）。
pub fn source(index: i32) -> Source {
    usize::try_from(index)
        .ok()
        .and_then(|i| Source::ALL.get(i).copied())
        .unwrap_or(Source::ClaudeCode)
}

/// 把進行中的區塊轉成卡片資料。
pub fn active_block(view: &BlockView, source: Source, limit: u64, vc: &Vc) -> ActiveBlock {
    let b = &view.block;
    let tz = &vc.tz;
    let remaining = (b.end.duration_since(vc.now).as_secs() / 60).max(0);
    let used = b.totals.tokens.total();
    let ratio = |v: u64| {
        if limit > 0 {
            (v as f64 / limit as f64) as f32
        } else {
            0.0
        }
    };
    let projected_tokens = view.projection.map(|p| p.total_tokens).unwrap_or(used);
    ActiveBlock {
        present: true,
        source: source.display_name().into(),
        started: format::time(b.start, tz).into(),
        ends: format::time(b.end, tz).into(),
        remaining: format::minutes(vc.zh, remaining).into(),
        cost: format::usd(b.totals.cost_usd).into(),
        tokens: format::tokens(used).into(),
        burn: view
            .burn
            .map(|r| {
                let c = format::usd(r.cost_per_hour);
                vc.t(&format!("{c}/h"), &format!("{c}/小時"))
            })
            .unwrap_or_else(|| "—".into())
            .into(),
        projected_cost: view
            .projection
            .map(|p| format::usd(p.total_cost))
            .unwrap_or_else(|| format::usd(b.totals.cost_usd))
            .into(),
        projected_tokens: format!("{} tokens", format::tokens(projected_tokens)).into(),
        used_ratio: ratio(used),
        projected_ratio: ratio(projected_tokens),
        limit: if limit == 0 {
            vc.t("No limit", "沒有上限")
        } else {
            let l = format::tokens(limit);
            vc.t(
                &format!("Limit {l} (largest past block)"),
                &format!("上限 {l}（歷史最大區塊）"),
            )
        }
        .into(),
        models: b.models.join(", ").into(),
    }
}

pub fn headers(vc: &Vc) -> Vec<String> {
    [
        ("Block start", "區塊開始"),
        ("Status", "狀態"),
        ("Active time", "使用時間"),
        ("Requests", "請求"),
        ("Total tokens", "總 Token"),
        ("Cost (USD)", "費用（USD）"),
        ("Cost / hour", "每小時費用"),
        ("Models", "模型"),
    ]
    .iter()
    .map(|(en, zh)| vc.t(en, zh))
    .collect()
}

pub fn render(ui: &AppWindow, vc: &Vc, report: &BlocksReport, table: &mut SortableTable) {
    let data = ui.global::<BlocksData>();
    let source = report.source;
    let tz = &vc.tz;
    data.set_active(
        report
            .active
            .as_ref()
            .map(|a| active_block(a, source, report.token_limit, vc))
            .unwrap_or_default(),
    );

    // 最近 30 個區塊的費用（由舊到新）
    let points = report
        .blocks
        .iter()
        .take(30)
        .rev()
        .map(|v| {
            let b = &v.block;
            let cost = b.totals.cost_usd;
            chart::Point {
                label: format::local(b.start, tz, "%m/%d"),
                values: chart::single(source, cost),
                tip: format!(
                    "{} – {}\n{}: {}   Token: {}\n{}: {}",
                    format::date_time(b.start, tz),
                    format::time(b.end, tz),
                    vc.t("Cost", "費用"),
                    format::usd(cost),
                    format::tokens(b.totals.tokens.total()),
                    vc.t("Requests", "請求"),
                    format::int(b.totals.requests),
                ),
            }
        })
        .collect();
    let chart = chart::build(points, format::usd);
    data.set_chart(chart.bars);
    data.set_y_labels(chart.y_labels);

    table.set_rows(
        report
            .blocks
            .iter()
            .map(|v| {
                let b = &v.block;
                let active_minutes = match (b.first_activity, b.last_activity) {
                    (Some(f), Some(l)) => l.duration_since(f).as_secs() / 60,
                    _ => 0,
                };
                vec![
                    Cell::keyed(format::date_time(b.start, tz), b.start.to_string()),
                    Cell::text(if b.is_active {
                        vc.t("Active", "進行中")
                    } else {
                        vc.t("Ended", "已結束")
                    }),
                    Cell::num(
                        format::minutes(vc.zh, active_minutes),
                        active_minutes as f64,
                    ),
                    Cell::num(format::int(b.totals.requests), b.totals.requests as f64),
                    Cell::num(
                        format::int(b.totals.tokens.total()),
                        b.totals.tokens.total() as f64,
                    ),
                    Cell::num(format::usd_plain(b.totals.cost_usd), b.totals.cost_usd),
                    Cell::num(
                        v.burn
                            .map(|r| format::usd_plain(r.cost_per_hour))
                            .unwrap_or_default(),
                        v.burn.map(|r| r.cost_per_hour).unwrap_or(0.0),
                    ),
                    Cell::text(b.models.join(", ")),
                ]
            })
            .collect(),
    );
    data.set_rows(table.model());
}
