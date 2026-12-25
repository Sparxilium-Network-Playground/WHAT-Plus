//! 協定中使用的資料型別。

use serde::{Deserialize, Serialize};

/// 公鑰的角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// 管理客戶端：設定報告、頻道、來源公鑰。
    Admin,
    /// 來源端：只能上傳用量紀錄。
    Agent,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::Agent => "agent",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "admin" => Some(Role::Admin),
            "agent" => Some(Role::Agent),
            _ => None,
        }
    }
}

/// 報告語言（每個 Discord 目的地各自設定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "en")]
    En,
    #[serde(rename = "zh-TW")]
    ZhTw,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::ZhTw => "zh-TW",
        }
    }

    /// 未知代碼回退為英文。
    pub fn from_code(code: &str) -> Language {
        match code {
            "zh-TW" => Language::ZhTw,
            _ => Language::En,
        }
    }
}

/// 已註冊的公鑰。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyInfo {
    pub id: i64,
    pub name: String,
    pub role: Role,
    /// `SHA256:...`
    pub fingerprint: String,
    /// OpenSSH 單行格式（`ssh-ed25519 AAAA... comment`）。
    pub public_key: String,
    /// 這把公鑰另外限制的 CIDR；空陣列表示只套用全域白名單。
    pub allowed_cidrs: Vec<String>,
    pub enabled: bool,
    /// RFC 3339；從未連線時為 `None`。
    pub last_seen_at: Option<String>,
    pub last_seen_ip: Option<String>,
    /// 最近一次連線從哪個入口進來（0.2.12 起；較舊的伺服器不送）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_entry: Option<ConnectionEntry>,
    /// 最近一次連線的程式與版本，例如 `whatplus-agent/0.2.12`（0.2.12 起）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_client: Option<String>,
    /// 此來源上傳的紀錄數（admin 為 0）。
    pub record_count: u64,
}

/// 連線從伺服器的哪個入口進來。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionEntry {
    /// SSH port。
    Direct,
    /// WebSocket 入口（Cloudflare Tunnel 或其他反向代理後面）。
    #[serde(rename = "websocket")]
    WebSocket,
}

impl ConnectionEntry {
    pub fn as_str(self) -> &'static str {
        match self {
            ConnectionEntry::Direct => "direct",
            ConnectionEntry::WebSocket => "websocket",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "direct" => Some(ConnectionEntry::Direct),
            "websocket" => Some(ConnectionEntry::WebSocket),
            _ => None,
        }
    }
}

/// 新增或修改來源公鑰。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentKeyInput {
    pub name: String,
    pub public_key: String,
    pub allowed_cidrs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscordChannel {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscordGuild {
    pub id: String,
    pub name: String,
    pub channels: Vec<DiscordChannel>,
}

/// 報告的 Discord 目的地。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Destination {
    /// 新增時填 0。
    pub id: i64,
    pub name: String,
    pub guild_id: String,
    pub guild_name: String,
    pub channel_id: String,
    pub channel_name: String,
    pub language: Language,
    pub enabled: bool,
    /// 最近一次發送結果（唯讀，伺服器填入）。
    #[serde(default)]
    pub last_result: Option<String>,
}

/// 報告要包含的段落與篩選。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportContent {
    pub totals: bool,
    pub by_tool: bool,
    pub by_model: bool,
    pub by_machine: bool,
    pub top_projects: bool,
    pub tokens: bool,
    /// 「各模型」列出哪些模型（2026-12-03 加入；舊的設定沒有這欄，用預設值）。
    #[serde(default)]
    pub models: ModelListing,
    /// 放寬「各模型」的數量上限到 [`ModelListing::MAX_EXPANDED`]，放不下時分成多則訊息
    /// （0.2.21 加入；較舊的伺服器會忽略）。
    #[serde(default)]
    pub expand_models: bool,
    /// 總計旁顯示與上一期的差距（2026-12-03 加入；舊的設定沒有這欄，預設開啟）。
    #[serde(default = "default_true")]
    pub compare: bool,
    /// 只統計這些機器與工具（空的代表全部；2026-12-03 加入）。
    #[serde(default)]
    pub filter: what_query::AnalysisFilter,
}

fn default_true() -> bool {
    true
}

impl ReportContent {
    pub fn validate(&self) -> Result<(), String> {
        self.models.validate(self.expand_models)?;
        self.filter.validate()
    }
}

/// 報告「各模型」段落要列出的模型；沒列出的併入「其他」。模型依費用由高到低排序。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ModelListing {
    /// 全部列出（沒有放寬上限時，超過 Discord 欄位長度的最後幾個仍會併入「其他」）。
    All,
    /// 只列出費用最高的幾個。
    Top(u32),
    /// 只列出費用至少這個金額（USD）的模型。
    MinCost(f64),
}

impl Default for ModelListing {
    fn default() -> Self {
        ModelListing::Top(8)
    }
}

impl ModelListing {
    pub const MAX_TOP: u32 = 50;
    /// 放寬上限時，任何列出方式最多列出的模型數。
    pub const MAX_EXPANDED: u32 = 256;
    pub const MAX_MIN_COST: f64 = 1_000_000.0;

    pub fn validate(&self, expanded: bool) -> Result<(), String> {
        let max_top = if expanded {
            Self::MAX_EXPANDED
        } else {
            Self::MAX_TOP
        };
        match *self {
            ModelListing::All => Ok(()),
            ModelListing::Top(n) if (1..=max_top).contains(&n) => Ok(()),
            ModelListing::Top(_) => {
                Err(format!("number of models must be between 1 and {max_top}"))
            }
            ModelListing::MinCost(c) if c.is_finite() && c > 0.0 && c <= Self::MAX_MIN_COST => {
                Ok(())
            }
            ModelListing::MinCost(_) => Err(format!(
                "minimum model cost must be greater than 0 and at most {}",
                Self::MAX_MIN_COST
            )),
        }
    }
}

impl Default for ReportContent {
    fn default() -> Self {
        Self {
            totals: true,
            by_tool: true,
            by_model: true,
            by_machine: true,
            top_projects: false,
            tokens: true,
            models: ModelListing::default(),
            expand_models: false,
            compare: true,
            filter: what_query::AnalysisFilter::default(),
        }
    }
}

/// 排程週期。時間以伺服器設定的時區解讀。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleKind {
    /// 每天 `hour:minute` 送前一天。
    Daily { hour: u8, minute: u8 },
    /// 每週 `weekday`（1 = 週一 … 7 = 週日）`hour:minute` 送前 7 天。
    Weekly { weekday: u8, hour: u8, minute: u8 },
    /// 每月 1 號 `hour:minute` 送上個月。
    Monthly { hour: u8, minute: u8 },
}

impl ScheduleKind {
    pub fn validate(&self) -> Result<(), String> {
        let (hour, minute) = match *self {
            ScheduleKind::Daily { hour, minute } | ScheduleKind::Monthly { hour, minute } => {
                (hour, minute)
            }
            ScheduleKind::Weekly {
                weekday,
                hour,
                minute,
            } => {
                if !(1..=7).contains(&weekday) {
                    return Err("weekday must be 1-7".into());
                }
                (hour, minute)
            }
        };
        if hour > 23 || minute > 59 {
            return Err("time must be within 00:00-23:59".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    /// 新增時填 0。
    pub id: i64,
    pub name: String,
    pub kind: ScheduleKind,
    pub destination_ids: Vec<i64>,
    pub content: ReportContent,
    pub enabled: bool,
    /// 最近一次執行的時間（唯讀，RFC 3339）。
    #[serde(default)]
    pub last_run_at: Option<String>,
    /// 最近一次執行的結果（唯讀）：各頻道的結果，或 `RUN_WAITING`、`RUN_MISSED`。
    /// 0.2.16 之前的伺服器不會填。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_result: Option<String>,
}

/// `Schedule::last_result`：排程剛建立或修改，還沒到第一次發送的時間。
pub const RUN_WAITING: &str = "waiting for next run";
/// `Schedule::last_result`：伺服器停機太久，沒有補送。
pub const RUN_MISSED: &str = "missed (server was offline)";

/// 手動推送的期間。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManualRange {
    Today,
    Yesterday,
    Last7Days,
    Last30Days,
    ThisMonth,
    LastMonth,
    /// 0.2.20 加入；較舊的伺服器會回 `unsupported request`。
    ThisYear,
    /// 自訂的起訖日期（含頭尾，伺服器時區），0.2.20 加入。
    Between {
        since: jiff::civil::Date,
        until: jiff::civil::Date,
    },
}

impl ManualRange {
    /// 自訂期間最長幾天。
    pub const MAX_DAYS: i64 = 366;

    pub fn validate(&self) -> Result<(), String> {
        if let Self::Between { since, until } = self {
            if since > until {
                return Err("the start date is after the end date".into());
            }
            let days = since.duration_until(*until).as_hours() / 24 + 1;
            if days > Self::MAX_DAYS {
                return Err(format!("the period is longer than {} days", Self::MAX_DAYS));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerStatus {
    pub server_version: String,
    pub timezone: String,
    pub host_fingerprint: String,
    /// Discord 連線狀態的說明文字（英文）。
    pub discord: String,
    pub agents: u64,
    pub records: u64,
    pub allowed_cidrs: Vec<String>,
    pub last_report_at: Option<String>,
    pub last_report_result: Option<String>,
    /// WebSocket 入口的設定（0.2.12 起；`None` 代表伺服器較舊、沒有回報）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub websocket: Option<WebSocketStatus>,
}

/// WebSocket 入口（給外網來源端）的設定，唯讀。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSocketStatus {
    /// `None` 代表關閉。
    pub port: Option<u16>,
    /// 採信代理標頭的位址（CIDR）。
    pub trusted_proxies: Vec<String>,
}

/// 價格表自動更新設定。時間以伺服器時區解讀。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PricingSettings {
    /// 每天在 `hour:minute` 自動下載最新價格表。預設關閉：伺服器只在手動更新時連到價格表網站。
    pub auto_update: bool,
    pub hour: u8,
    pub minute: u8,
}

impl Default for PricingSettings {
    fn default() -> Self {
        Self {
            auto_update: false,
            hour: 4,
            minute: 0,
        }
    }
}

impl PricingSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.hour > 23 || self.minute > 59 {
            return Err("time must be within 00:00-23:59".into());
        }
        Ok(())
    }
}

/// 價格搜尋一次最多回傳的筆數。
pub const PRICE_SEARCH_LIMIT: usize = 100;
/// 價格搜尋關鍵字的長度上限（字元）。
pub const PRICE_QUERY_MAX_CHARS: usize = 100;

/// 一個模型的單價（美元／每 100 萬 token）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelPrice {
    pub model: String,
    pub input: f64,
    pub output: f64,
    pub cache_write: f64,
    pub cache_read: f64,
    /// 長上下文（通常超過 200K token）的輸入與輸出單價；沒有分段計價時為 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_long: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_long: Option<f64>,
}

/// 伺服器使用中的價格表。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PricingSource {
    /// 伺服器程式內建的價格表（建置時的版本）。
    Embedded,
    /// 從價格表網站下載的版本。
    Downloaded,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PricingStatus {
    pub settings: PricingSettings,
    pub source: PricingSource,
    /// 下載的時間（RFC 3339）；內建價格表為 `None`。
    pub fetched_at: Option<String>,
    /// 價格表中的模型數；內建價格表為 `None`。
    pub models: Option<u64>,
    /// 最近一次更新嘗試（手動或自動）的時間與結果。
    pub last_attempt_at: Option<String>,
    pub last_result: Option<String>,
    /// 下一次自動更新的時間（伺服器時區，`YYYY-MM-DD HH:MM`）；自動更新關閉時為 `None`。
    pub next_auto_update_at: Option<String>,
    /// 由伺服器計價的紀錄數。
    pub priced_records: u64,
    /// 舊版來源端上傳、沿用來源端費用的紀錄數。來源端更新後重新上傳就會變成伺服器計價。
    pub legacy_records: u64,
    pub timezone: String,
}

/// 報告預覽：與送到 Discord 的 embed 內容相同，讓客戶端畫出接近 Discord 的樣子。
/// 文字含 Discord Markdown（粗體、斜體），資料值已由伺服器跳脫。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct EmbedPreview {
    pub title: String,
    pub description: String,
    /// 左側色條，0xRRGGBB。
    pub color: u32,
    pub fields: Vec<EmbedField>,
    pub footer: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbedField {
    pub name: String,
    pub value: String,
}

#[cfg(test)]
mod compat_tests {
    use super::*;

    /// 舊的排程設定沒有 `expand_models`；勾選後數量上限從 50 放寬到 256。
    #[test]
    fn expanded_models_limit() {
        let mut json = serde_json::to_value(ReportContent::default()).unwrap();
        json.as_object_mut().unwrap().remove("expand_models");
        let mut content: ReportContent = serde_json::from_value(json).unwrap();
        assert!(!content.expand_models);
        content.models = ModelListing::Top(256);
        assert!(content.validate().is_err());
        content.expand_models = true;
        assert!(content.validate().is_ok());
        content.models = ModelListing::Top(257);
        assert!(content.validate().is_err());
    }

    /// 舊版伺服器的 `KeyInfo`／`ServerStatus` 沒有新欄位，新版客戶端仍能讀取。
    #[test]
    fn key_info_without_new_fields() {
        let key: KeyInfo = serde_json::from_str(
            r#"{"id":1,"name":"a","role":"agent","fingerprint":"SHA256:x","public_key":"k",
               "allowed_cidrs":[],"enabled":true,"last_seen_at":null,"last_seen_ip":null,
               "record_count":0}"#,
        )
        .unwrap();
        assert_eq!(key.last_seen_entry, None);
        assert_eq!(key.last_client, None);
        let status: ServerStatus = serde_json::from_str(
            r#"{"server_version":"0.2.9","timezone":"UTC","host_fingerprint":"f","discord":"ok",
               "agents":0,"records":0,"allowed_cidrs":[],"last_report_at":null,
               "last_report_result":null}"#,
        )
        .unwrap();
        assert_eq!(status.websocket, None);
        assert_eq!(
            serde_json::to_string(&ConnectionEntry::WebSocket).unwrap(),
            r#""websocket""#
        );
    }
}
