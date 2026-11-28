//! 用 [`PricingInput`] 計算費用。邏輯與 ccusage 各 adapter 相同，
//! 只是改成從上傳的原始欄位重建 ccusage 的輸入型別。

use std::collections::BTreeSet;

use ccusage_adapter_codex::{CodexServiceTier, CodexSpeedPolicy, CodexTokenUsageEvent};
use ccusage_core::{
    PricingMap, TimestampMs, TokenUsageRaw, cli::AgentReportKind, cli::CostMode,
    model_aliases::resolve_model_name,
};
use jiff::Timestamp;
use what_core::{
    AntigravityPricingInput, ClaudePricingInput, CodexPricingInput, PricingInput, UsageRecord,
};

use crate::PricingTable;

/// 計價結果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Priced {
    pub cost_usd: f64,
    /// 價格表找不到這個模型（費用為 0，可能低估）。
    pub pricing_missing: bool,
}

impl PricingTable {
    /// 計算一筆紀錄的費用。`timestamp` 用來挑選當時有效的價格。
    pub fn price(&self, input: &PricingInput, timestamp: Timestamp) -> Priced {
        let map = self.ccusage_map();
        let ts = TimestampMs::from_millis(timestamp.as_millisecond());
        let priced = match input {
            PricingInput::Claude(c) => claude(c, ts, map),
            PricingInput::Codex(c) => codex(c, timestamp, map),
            PricingInput::Antigravity(a) => antigravity(a, ts, map),
        };
        Priced {
            cost_usd: if priced.cost_usd.is_finite() && priced.cost_usd >= 0.0 {
                priced.cost_usd
            } else {
                0.0
            },
            ..priced
        }
    }

    /// 有計價資料的紀錄重新計價；沒有的保持原值。回傳是否有計價資料。
    pub fn apply(&self, record: &mut UsageRecord) -> bool {
        let Some(input) = &record.pricing else {
            return false;
        };
        let priced = self.price(input, record.timestamp);
        record.cost_usd = priced.cost_usd;
        record.pricing_missing = priced.pricing_missing;
        true
    }
}

// ───────────────────────────── Claude Code ─────────────────────────────

/// ccusage 的 `TokenUsageRaw` 有部分欄位不公開，只能經由 JSON 建立。
fn claude_usage(c: &ClaudePricingInput) -> TokenUsageRaw {
    let speed = match c.speed.as_deref() {
        Some("fast") => Some("fast"),
        Some("standard") => Some("standard"),
        _ => None,
    };
    let split = c.cache_creation_split.map(|(m5, h1)| {
        serde_json::json!({ "ephemeral_5m_input_tokens": m5, "ephemeral_1h_input_tokens": h1 })
    });
    let value = serde_json::json!({
        "input_tokens": c.input_tokens,
        "output_tokens": c.output_tokens,
        "cache_creation_input_tokens": c.cache_creation_input_tokens,
        "cache_read_input_tokens": c.cache_read_input_tokens,
        "speed": speed,
        "cache_creation": split,
    });
    serde_json::from_value(value).unwrap_or_default()
}

fn claude(c: &ClaudePricingInput, ts: TimestampMs, map: &PricingMap) -> Priced {
    let usage = claude_usage(c);
    let log_cost = c.log_cost_usd.filter(|v| v.is_finite() && *v >= 0.0);
    let model = c.model.as_deref();
    let cost = ccusage_core::calculate_cost_for_usage_at(
        model,
        usage,
        log_cost,
        Some(ts),
        CostMode::Auto,
        Some(map),
    );
    let pricing_missing = ccusage_core::missing_pricing_model_for_usage(
        model,
        usage,
        log_cost,
        CostMode::Auto,
        Some(map),
    )
    .is_some();
    Priced {
        cost_usd: cost,
        pricing_missing,
    }
}

/// 從 ccusage 的 `TokenUsageRaw` 取出快取寫入的 TTL 拆分（欄位不公開，只能讀 Debug 輸出）。
pub fn claude_cache_split(usage: &TokenUsageRaw) -> Option<(u64, u64)> {
    let text = format!("{:?}", usage.cache_creation?);
    let number = |name: &str| -> Option<u64> {
        let rest = &text[text.find(name)? + name.len()..];
        let digits: String = rest
            .trim_start_matches([':', ' '])
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    };
    Some((
        number("ephemeral_5m_input_tokens")?,
        number("ephemeral_1h_input_tokens")?,
    ))
}

// ───────────────────────────── Codex ─────────────────────────────

pub fn tier_name(tier: CodexServiceTier) -> &'static str {
    match tier {
        CodexServiceTier::Standard => "standard",
        CodexServiceTier::Fast => "fast",
        CodexServiceTier::Flex => "flex",
        CodexServiceTier::Ultrafast => "ultrafast",
    }
}

fn parse_tier(name: &str) -> Option<CodexServiceTier> {
    match name {
        "standard" => Some(CodexServiceTier::Standard),
        "fast" => Some(CodexServiceTier::Fast),
        "flex" => Some(CodexServiceTier::Flex),
        "ultrafast" => Some(CodexServiceTier::Ultrafast),
        _ => None,
    }
}

/// 來源端電腦設定的預設 service tier（ccusage 的 `CodexSpeed::Auto` 偵測結果）。
pub fn codex_default_tier(policy: CodexSpeedPolicy) -> &'static str {
    match policy {
        CodexSpeedPolicy::Auto(t) | CodexSpeedPolicy::Forced(t) => tier_name(t),
    }
}

fn codex(c: &CodexPricingInput, timestamp: Timestamp, map: &PricingMap) -> Priced {
    let event = CodexTokenUsageEvent {
        session_id: String::new(),
        response_id: None,
        // ccusage 只接受固定長度的 `YYYY-MM-DDTHH:MM:SS.mmmZ`。
        timestamp: timestamp.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
        model: Some(c.model.clone()),
        input_tokens: c.input_tokens,
        cached_input_tokens: c.cached_input_tokens,
        cache_creation_tokens: c.cache_creation_tokens,
        output_tokens: c.output_tokens,
        reasoning_output_tokens: c.reasoning_output_tokens,
        total_tokens: c.total_tokens,
        is_fallback_model: c.is_fallback_model,
        service_tier: c.service_tier.as_deref().and_then(parse_tier),
    };
    let speed =
        CodexSpeedPolicy::Auto(parse_tier(&c.default_tier).unwrap_or(CodexServiceTier::Standard));
    // 單一事件建成一個 group 交給 ccusage 計價，沿用其長上下文分段與 service tier 規則。
    let Some(group) = ccusage_adapter_codex::aggregate_events(
        std::slice::from_ref(&event),
        AgentReportKind::Daily,
        Some("UTC"),
    )
    .ok()
    .and_then(|groups| groups.into_values().next()) else {
        return Priced {
            cost_usd: 0.0,
            pricing_missing: true,
        };
    };
    Priced {
        cost_usd: ccusage_adapter_codex::calculate_group_cost(&group, map, speed),
        pricing_missing: group.models.iter().any(|(model, usage)| {
            ccusage_adapter_codex::codex_model_missing_pricing(model, usage, map)
        }),
    }
}

// ───────────────────────────── Antigravity ─────────────────────────────

/// 移植自 ccusage `calculate_antigravity_cost` / `missing_antigravity_pricing`（未公開）。
/// 差異：
/// - `LoadedEntry` 不保留 API provider，改以模型名稱是否為 `gemini-*` 判斷是否嘗試 Google 前綴。
/// - 先在所有候選名稱中找**完全相符**的價格，都沒有才做模糊比對。ccusage 對裸名稱直接模糊比對，
///   新模型（例如 `gemini-4-hydrogen`）會對到其他平台的同名條目
///   （`databricks/system.ai.gemini-4-hydrogen`），價格不對。
fn antigravity(a: &AntigravityPricingInput, ts: TimestampMs, map: &PricingMap) -> Priced {
    let usage = TokenUsageRaw {
        input_tokens: a.input_tokens,
        output_tokens: a.output_tokens,
        cache_creation_input_tokens: a.cache_creation_input_tokens,
        cache_read_input_tokens: a.cache_read_input_tokens,
        speed: None,
        cache_creation: None,
    };
    let total = usage
        .input_tokens
        .saturating_add(usage.output_tokens)
        .saturating_add(usage.cache_creation_input_tokens)
        .saturating_add(usage.cache_read_input_tokens);
    let model = a.model.as_str();
    let candidates = antigravity_model_candidates(model);
    let at = |c: &String| {
        ccusage_core::calculate_cost_for_usage_at(
            Some(c),
            usage,
            None,
            Some(ts),
            CostMode::Calculate,
            Some(map),
        )
    };
    let cost = if gemini_flash_pricing_alias(model).is_some() {
        candidates
            .iter()
            .find_map(|c| find_exact_pricing_with_alias(map, c))
            .map(|p| ccusage_core::calculate_cost_from_pricing(usage, p))
    } else {
        candidates
            .iter()
            .find(|c| map.find_exact(c).is_some())
            .or_else(|| candidates.iter().find(|c| map.find(c).is_some()))
            .map(at)
    };
    Priced {
        cost_usd: cost.unwrap_or(0.0),
        pricing_missing: total > 0 && cost.is_none(),
    }
}

const GOOGLE_PRICING_PREFIXES: [&str; 4] = ["google", "gemini", "vertex_ai", "openrouter/google"];

fn gemini_flash_pricing_alias(model: &str) -> Option<&'static str> {
    match model {
        "gemini-3.8-flash-high" | "gemini-3.8-flash-medium" | "gemini-3.8-flash-low" => {
            Some("gemini-3.8-flash")
        }
        "gemini-3.7-flash-high" | "gemini-3.7-flash-medium" | "gemini-3.7-flash-low" => {
            Some("gemini-3.7-flash")
        }
        "gemini-3.6-flash-high" | "gemini-3.6-flash-medium" | "gemini-3.6-flash-low" => {
            Some("gemini-3.6-flash")
        }
        _ => None,
    }
}

fn antigravity_model_candidates(model: &str) -> Vec<String> {
    let mut models = vec![model];
    models.extend(gemini_flash_pricing_alias(model));
    let google = model.starts_with("gemini");
    let mut out = Vec::new();
    for m in models {
        out.push(m.to_string());
        if google {
            out.extend(GOOGLE_PRICING_PREFIXES.iter().map(|p| format!("{p}/{m}")));
        }
    }
    let mut seen = BTreeSet::new();
    out.retain(|c| seen.insert(c.clone()));
    out
}

fn find_exact_pricing_with_alias(map: &PricingMap, model: &str) -> Option<ccusage_core::Pricing> {
    map.find_exact_with_fallback(model).or_else(|| {
        let alias = resolve_model_name(model);
        (alias.as_ref() != model)
            .then(|| map.find_exact_with_fallback(alias.as_ref()))
            .flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts() -> Timestamp {
        "2026-11-01T00:00:00Z".parse().unwrap()
    }

    fn claude_input(split: Option<(u64, u64)>, log_cost: Option<f64>) -> PricingInput {
        PricingInput::Claude(ClaudePricingInput {
            model: Some("claude-sonnet-4-5".into()),
            input_tokens: 1000,
            output_tokens: 500,
            cache_creation_input_tokens: 2000,
            cache_read_input_tokens: 4000,
            cache_creation_split: split,
            speed: None,
            log_cost_usd: log_cost,
        })
    }

    #[test]
    fn claude_cost_matches_ccusage() {
        let table = PricingTable::embedded();
        let usage: TokenUsageRaw = serde_json::from_value(serde_json::json!({
            "input_tokens": 1000, "output_tokens": 500,
            "cache_creation_input_tokens": 2000, "cache_read_input_tokens": 4000,
            "cache_creation": { "ephemeral_5m_input_tokens": 500, "ephemeral_1h_input_tokens": 1500 }
        }))
        .unwrap();
        assert_eq!(claude_cache_split(&usage), Some((500, 1500)));
        let expected = ccusage_core::calculate_cost_for_usage_at(
            Some("claude-sonnet-4-5"),
            usage,
            None,
            Some(TimestampMs::from_millis(ts().as_millisecond())),
            CostMode::Calculate,
            Some(table.ccusage_map()),
        );
        let priced = table.price(&claude_input(Some((500, 1500)), None), ts());
        assert!(expected > 0.0);
        assert!((priced.cost_usd - expected).abs() < 1e-12);
        assert!(!priced.pricing_missing);
        // 1 小時快取比 5 分鐘貴，拆分有被採用。
        let unsplit = table.price(&claude_input(None, None), ts());
        assert!(priced.cost_usd > unsplit.cost_usd);
    }

    #[test]
    fn claude_log_cost_wins_and_bad_values_are_ignored() {
        let table = PricingTable::embedded();
        assert_eq!(
            table.price(&claude_input(None, Some(1.25)), ts()).cost_usd,
            1.25
        );
        let computed = table.price(&claude_input(None, None), ts()).cost_usd;
        assert_eq!(
            table
                .price(&claude_input(None, Some(f64::NAN)), ts())
                .cost_usd,
            computed
        );
        assert_eq!(
            table.price(&claude_input(None, Some(-5.0)), ts()).cost_usd,
            computed
        );
    }

    #[test]
    fn codex_tier_changes_cost() {
        let table = PricingTable::embedded();
        let input = |tier: Option<&str>| {
            PricingInput::Codex(CodexPricingInput {
                model: "gpt-5".into(),
                input_tokens: 10_000,
                cached_input_tokens: 2_000,
                cache_creation_tokens: 0,
                output_tokens: 1_000,
                reasoning_output_tokens: 200,
                total_tokens: 11_000,
                is_fallback_model: false,
                service_tier: tier.map(str::to_string),
                default_tier: "standard".into(),
            })
        };
        let standard = table.price(&input(None), ts());
        assert!(standard.cost_usd > 0.0);
        assert!(!standard.pricing_missing);
        let flex = table.price(&input(Some("flex")), ts());
        assert_ne!(standard.cost_usd, flex.cost_usd);
        // 小數秒不是 3 位數時 ccusage 解析不了，必須先格式化成固定長度。
        let fractional: Timestamp = "2026-11-01T00:00:00.08Z".parse().unwrap();
        assert_eq!(table.price(&input(None), fractional), standard);
    }

    #[test]
    fn unknown_model_is_flagged() {
        let table = PricingTable::embedded();
        let priced = table.price(
            &PricingInput::Antigravity(AntigravityPricingInput {
                model: "no-such-model-xyz".into(),
                input_tokens: 10,
                output_tokens: 10,
                cache_creation_input_tokens: 0,
                cache_read_input_tokens: 0,
            }),
            ts(),
        );
        assert_eq!(priced.cost_usd, 0.0);
        assert!(priced.pricing_missing);
    }

    /// 新的 Gemini 模型要用 Google 自己的價格（`gemini/…`），不能模糊對到其他平台的同名條目
    /// （例如 `databricks/system.ai.gemini-4-hydrogen`）。
    #[test]
    fn antigravity_prefers_exact_google_entry() {
        // 內嵌快照只保留 Claude／OpenAI；Gemini 的價格要下載後才有，所以用完整的 LiteLLM 檔案。
        let dir = tempfile::tempdir().unwrap();
        crate::store_update(
            dir.path(),
            include_str!("../../../vendor/pricing/litellm-pricing.json"),
            "https://example.test",
            ts(),
        )
        .unwrap();
        let table = PricingTable::load(dir.path());
        assert!(table.has_model("databricks/system.ai.gemini-4-hydrogen"));
        let price = |model: &str| {
            table.price(
                &PricingInput::Antigravity(AntigravityPricingInput {
                    model: model.into(),
                    input_tokens: 1_000_000,
                    output_tokens: 1_000_000,
                    cache_creation_input_tokens: 0,
                    cache_read_input_tokens: 0,
                }),
                ts(),
            )
        };
        let bare = price("gemini-4-hydrogen");
        let google = price("gemini/gemini-4-hydrogen");
        assert!(!bare.pricing_missing);
        assert!(google.cost_usd > 0.0);
        assert!(
            (bare.cost_usd - google.cost_usd).abs() < 1e-9,
            "{} vs {}",
            bare.cost_usd,
            google.cost_usd
        );
    }

    #[test]
    fn antigravity_candidates_follow_ccusage_order() {
        assert_eq!(
            antigravity_model_candidates("gemini-3.7-flash-medium"),
            [
                "gemini-3.7-flash-medium",
                "google/gemini-3.7-flash-medium",
                "gemini/gemini-3.7-flash-medium",
                "vertex_ai/gemini-3.7-flash-medium",
                "openrouter/google/gemini-3.7-flash-medium",
                "gemini-3.7-flash",
                "google/gemini-3.7-flash",
                "gemini/gemini-3.7-flash",
                "vertex_ai/gemini-3.7-flash",
                "openrouter/google/gemini-3.7-flash",
            ]
        );
        assert_eq!(
            antigravity_model_candidates("claude-sonnet-4-6"),
            ["claude-sonnet-4-6"]
        );
    }
}
