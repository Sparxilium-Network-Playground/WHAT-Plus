//! 分析頁共用：顯示語言與時區、統計卡、各來源拆分、圖表 tooltip。

use jiff::{Timestamp, tz::TimeZone};
use slint::{ModelRc, SharedString, VecModel};
use what_core::{ModelUsage, Source, UsageTotals};

use super::format;
use crate::StatCard;

/// 繪製時用的條件：介面語言、伺服器時區、現在時間。
pub struct Vc {
    pub zh: bool,
    pub tz: TimeZone,
    pub now: Timestamp,
}

impl Vc {
    pub fn t(&self, en: &str, zh: &str) -> String {
        if self.zh { zh } else { en }.to_string()
    }
}

pub fn strings(items: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    let items: Vec<SharedString> = items.into_iter().map(SharedString::from).collect();
    ModelRc::new(VecModel::from(items))
}

pub fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

pub fn tokens_requests(vc: &Vc, totals: &UsageTotals) -> String {
    let t = format::tokens(totals.tokens.total());
    let r = format::int(totals.requests);
    vc.t(
        &format!("{t} tokens · {r} requests"),
        &format!("{t} tokens · {r} 次請求"),
    )
}

/// 費用為主、token 與請求數為輔的統計卡。
pub fn cost_card(title: String, totals: &UsageTotals, vc: &Vc) -> StatCard {
    StatCard {
        title: title.into(),
        value: format::usd(totals.cost_usd).into(),
        detail: tokens_requests(vc, totals).into(),
    }
}

/// 各來源的小計，順序同 [`Source::ALL`]。
pub type BySource = [UsageTotals; Source::ALL.len()];

/// 把模型拆分依來源加總。
pub fn split_by_source(models: &[ModelUsage]) -> BySource {
    let mut out = BySource::default();
    for m in models {
        out[m.source.index()].merge(&m.totals);
    }
    out
}

/// 長條圖 tooltip：標題＋費用、token、各來源拆分。
pub fn tooltip(title: &str, parts: &BySource, vc: &Vc) -> String {
    let mut total = UsageTotals::default();
    for part in parts {
        total.merge(part);
    }
    let mut lines = vec![
        title.to_string(),
        format!(
            "{}: {}   Token: {}",
            vc.t("Cost", "費用"),
            format::usd(total.cost_usd),
            format::tokens(total.tokens.total())
        ),
    ];
    for (source, t) in Source::ALL.iter().zip(parts) {
        if t.requests > 0 {
            lines.push(format!(
                "  {}: {} · {}",
                source.display_name(),
                format::usd(t.cost_usd),
                format::tokens(t.tokens.total())
            ));
        }
    }
    lines.join("\n")
}

pub fn sources_text(sources: impl IntoIterator<Item = Source>) -> String {
    sources
        .into_iter()
        .map(|s| s.display_name())
        .collect::<Vec<_>>()
        .join(", ")
}
