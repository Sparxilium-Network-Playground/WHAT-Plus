//! 計價所需的原始資料。
//!
//! 來源端只負責讀日誌並把這些欄位原樣上傳；費用由伺服器用目前的價格表計算，
//! 價格表更新後也能用同一份資料重新計價。欄位與 ccusage 計價函式的輸入一一對應。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PricingInput {
    Claude(ClaudePricingInput),
    Codex(CodexPricingInput),
    Antigravity(AntigravityPricingInput),
}

/// Claude Code 一則 API 回應的 `message.usage`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClaudePricingInput {
    /// 日誌中的原始模型名稱（未經別名轉換）。
    pub model: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_read_input_tokens: u64,
    /// 快取寫入依 TTL 的拆分（5 分鐘、1 小時）；日誌沒有記錄時為 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_creation_split: Option<(u64, u64)>,
    /// `standard` 或 `fast`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<String>,
    /// 日誌本身記錄的費用（`costUSD`）；有值時優先採用。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_cost_usd: Option<f64>,
}

/// Codex 一個 token 用量事件。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodexPricingInput {
    pub model: String,
    /// 含快取的輸入總數（Codex 原始值）。
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub cache_creation_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_output_tokens: u64,
    pub total_tokens: u64,
    pub is_fallback_model: bool,
    /// 這則回應記錄的 service tier（`standard`、`fast`、`flex`、`ultrafast`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
    /// 來源端電腦 Codex 設定中的預設 service tier，事件沒有記錄時使用。
    pub default_tier: String,
}

/// Antigravity 一則回應；`output_tokens` 已包含思考 token。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AntigravityPricingInput {
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_read_input_tokens: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_tagged_and_omits_empty_fields() {
        let input = PricingInput::Claude(ClaudePricingInput {
            model: Some("claude-sonnet-4-5".into()),
            input_tokens: 1,
            output_tokens: 2,
            cache_creation_input_tokens: 3,
            cache_read_input_tokens: 4,
            cache_creation_split: None,
            speed: None,
            log_cost_usd: None,
        });
        let json = serde_json::to_string(&input).unwrap();
        assert!(json.starts_with(r#"{"kind":"claude""#), "{json}");
        assert!(!json.contains("speed"), "{json}");
        let back: PricingInput = serde_json::from_str(&json).unwrap();
        assert_eq!(back, input);
    }
}
