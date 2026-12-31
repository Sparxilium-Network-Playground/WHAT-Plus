//! 報告：期間計算 → 讀取紀錄 → 彙總 → 依語言產生卡片（Discord embed）。

pub mod aggregate;
pub mod card;
pub mod format;
pub mod period;

use anyhow::Result;
use what_core::UsageTotals;
use whatplus_proto::{Language, ReportContent};

use crate::app::App;
use crate::db::{Store, StoredRecord};
use card::Card;
use period::Period;

/// 上一期的總計（與上一期比較用）。
#[derive(Debug, Clone)]
pub struct Previous {
    pub label: String,
    pub totals: UsageTotals,
    /// 本期還沒結束，上一期只算到同一個時間點。
    pub partial: bool,
}

/// 產生一份報告；每張卡片是一則訊息，平常只有一張。
pub fn build(app: &App, period: &Period, content: &ReportContent, lang: Language) -> Result<Vec<Card>> {
    let records = load(&app.store, period, content)?;
    let mut data = aggregate::aggregate(&records);
    if content.totals && content.compare {
        let now = app.now();
        let prev = period.previous(&now)?;
        let records = load(&app.store, &prev, content)?;
        data.previous = Some(Previous {
            label: prev.label(),
            totals: UsageTotals::from_records(records.iter().map(|r| &r.record)),
            partial: period.is_partial(&now),
        });
    }
    Ok(format::render(
        &data,
        period,
        &app.settings.timezone_name,
        content,
        lang,
    ))
}

/// 讀取期間內的紀錄，套用機器與工具篩選。
fn load(store: &Store, period: &Period, content: &ReportContent) -> Result<Vec<StoredRecord>> {
    let filter = &content.filter;
    Ok(store
        .records_between(period.start.timestamp(), period.end.timestamp())?
        .into_iter()
        .filter(|r| {
            filter.has_machine(&r.agent_name)
                && filter.has_source(r.record.source)
                && filter.has_record(&r.record)
        })
        .collect())
}
