//! 請求與回應。伺服器依連線公鑰的角色決定哪些請求可以執行。

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use what_core::UsageRecord;

use crate::types::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// 連線後的第一個請求。
    Hello {
        client: String,
        protocol: u32,
    },

    // ---- agent ----
    /// 上傳一批紀錄（最多 [`crate::MAX_UPLOAD_BATCH`] 筆）。重複的紀錄會被覆寫，不會重複計算。
    Upload {
        records: Vec<UsageRecord>,
    },
    /// 查詢伺服器上這個來源最新一筆紀錄的時間。
    UploadState,

    // ---- admin ----
    Status,
    ListKeys,
    AddAgentKey {
        key: AgentKeyInput,
    },
    UpdateAgentKey {
        id: i64,
        name: String,
        allowed_cidrs: Vec<String>,
    },
    SetAgentKeyEnabled {
        id: i64,
        enabled: bool,
    },
    DeleteAgentKey {
        id: i64,
    },
    ListDiscordChannels,
    ListDestinations,
    SaveDestination {
        destination: Destination,
    },
    DeleteDestination {
        id: i64,
    },
    TestDestination {
        id: i64,
    },
    ListSchedules,
    SaveSchedule {
        schedule: Schedule,
    },
    DeleteSchedule {
        id: i64,
    },
    /// 產生報告文字但不發送。
    PreviewReport {
        range: ManualRange,
        content: ReportContent,
        language: Language,
    },
    /// 立即發送報告到指定目的地。
    SendReport {
        range: ManualRange,
        content: ReportContent,
        destination_ids: Vec<i64>,
        /// 指定所有頻道使用的語言；`None` 表示各頻道用自己設定的語言。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<Language>,
    },
    /// 用排程的設定（不必先儲存）產生最近一期的報告文字，不發送（2026-12-03 加入）。
    PreviewSchedule {
        schedule: Schedule,
        language: Language,
    },
    /// 用排程的設定（不必先儲存）立即把最近一期的報告發到它的頻道；不影響排程的執行紀錄（2026-12-03 加入）。
    RunSchedule {
        schedule: Schedule,
    },
    /// 價格表狀態與自動更新設定。
    GetPricing,
    SavePricingSettings {
        settings: PricingSettings,
    },
    /// 立即下載最新價格表並重新計算所有紀錄的費用。回傳更新後的狀態。
    UpdatePricing,
    /// 搜尋價格表中的模型（以空白分開的關鍵字，不分大小寫；空字串列出全部）。
    /// 最多回傳 [`PRICE_SEARCH_LIMIT`] 筆。
    SearchPrices {
        query: String,
    },
    /// 除錯資料（伺服器狀態、價格表、各機器各模型的紀錄統計、最近的 log），純文字。
    GetDiagnostics,
    /// 用量分析（總覽、期間報表、專案、Session、計費區塊），由伺服器依篩選條件計算。
    Analyze {
        query: what_query::AnalysisQuery,
        #[serde(default)]
        filter: what_query::AnalysisFilter,
    },
    /// 匯出用的明細（每天 × 機器 × 工具 × 專案 × 模型；2026-12-31 加入）。
    /// 一次放不下時，把 `offset` 加上收到的列數再要一次，直到收齊 `total` 列。
    ExportDetail {
        range: what_query::RangePreset,
        #[serde(default)]
        filter: what_query::AnalysisFilter,
        #[serde(default)]
        offset: u64,
    },
    /// 範圍內出現過的機器、工具、專案與模型，供匯出頁篩選（2026-12-31 加入）。
    ExportChoices { range: what_query::RangePreset },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Welcome {
        role: Role,
        name: String,
        server_version: String,
        protocol: u32,
    },
    Ok,
    /// 新增成功時回傳的 id。
    Saved {
        id: i64,
    },
    Error {
        message: String,
    },
    Uploaded {
        accepted: usize,
    },
    UploadState {
        latest: Option<Timestamp>,
        records: u64,
        /// 最新一筆附有計價資料的紀錄時間。來源端從這裡往後重送，
        /// 舊版來源端上傳的紀錄就會被補上計價資料。舊版伺服器沒有這個欄位。
        #[serde(default)]
        latest_priced: Option<Timestamp>,
    },
    Status {
        status: ServerStatus,
    },
    Keys {
        keys: Vec<KeyInfo>,
    },
    Guilds {
        guilds: Vec<DiscordGuild>,
    },
    Destinations {
        destinations: Vec<Destination>,
    },
    Schedules {
        schedules: Vec<Schedule>,
    },
    Preview {
        text: String,
        /// 舊版伺服器沒有這個欄位，客戶端改顯示 `text`。
        #[serde(default)]
        embed: Option<EmbedPreview>,
        /// 會送出的每一則訊息，第一則與 `embed` 相同。0.2.21 之前的伺服器沒有這個欄位。
        #[serde(default)]
        embeds: Vec<EmbedPreview>,
    },
    /// 每個目的地的發送結果。
    Sent {
        results: Vec<String>,
    },
    Pricing {
        status: PricingStatus,
    },
    PriceList {
        models: Vec<ModelPrice>,
        /// 符合條件的總數（可能多於回傳的筆數）。
        total: u64,
    },
    Diagnostics {
        text: String,
    },
    Analysis {
        result: Box<what_query::AnalysisResult>,
        /// 伺服器的時區（IANA 名稱），日期與時間都以此計算。
        timezone: String,
        /// 所有啟用中的來源機器名稱（篩選用）。
        machines: Vec<String>,
    },
    ExportDetail {
        rows: Vec<what_query::DetailRow>,
        total: u64,
        /// 伺服器的時區（IANA 名稱）與當地的今天；日期都以此計算。
        timezone: String,
        today: jiff::civil::Date,
    },
    ExportChoices {
        /// 費用高的在前；太多時只有前面的部分。
        rows: Vec<what_query::ChoiceRow>,
        total: u64,
    },
}

impl Response {
    pub fn error(message: impl Into<String>) -> Self {
        Response::Error {
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 原有的期間格式不變，舊版伺服器與客戶端仍看得懂。
    #[test]
    fn manual_range_format() {
        let json = |r: ManualRange| serde_json::to_string(&r).unwrap();
        assert_eq!(json(ManualRange::Last7Days), r#""last7_days""#);
        let custom = ManualRange::Between {
            since: jiff::civil::date(2026, 12, 10),
            until: jiff::civil::date(2026, 12, 16),
        };
        let text = json(custom);
        assert_eq!(
            text,
            r#"{"between":{"since":"2026-12-10","until":"2026-12-16"}}"#
        );
        assert_eq!(serde_json::from_str::<ManualRange>(&text).unwrap(), custom);
        assert!(custom.validate().is_ok());
        let range = |since, until| ManualRange::Between { since, until }.validate();
        let d = jiff::civil::date;
        assert!(range(d(2026, 12, 2), d(2026, 12, 1)).is_err());
        assert!(range(d(2024, 1, 1), d(2024, 12, 31)).is_ok());
        assert!(range(d(2025, 1, 1), d(2026, 1, 2)).is_err());
    }

    /// 舊版客戶端的 SendReport 沒有 language 欄位，仍要能解析（各頻道用自己的語言）。
    #[test]
    fn send_report_language_is_optional() {
        let req = |language| Request::SendReport {
            range: ManualRange::Today,
            content: ReportContent::default(),
            destination_ids: vec![1],
            language,
        };
        // None 不輸出欄位，等同舊版客戶端送出的 JSON。
        let old = serde_json::to_string(&req(None)).unwrap();
        assert!(!old.contains("language"), "{old}");
        let Request::SendReport { language, .. } = serde_json::from_str(&old).unwrap() else {
            panic!("wrong variant");
        };
        assert_eq!(language, None);

        let json = serde_json::to_string(&req(Some(Language::ZhTw))).unwrap();
        assert!(json.contains(r#""language":"zh-TW""#), "{json}");
    }
}
