//! 價格表內容：列出模型與單價，供管理介面瀏覽與搜尋。

use std::sync::OnceLock;

use ccusage_core::PricingMap;

use crate::PricingTable;

/// 一個模型的單價（美元／每 100 萬 token）。
#[derive(Debug, Clone, PartialEq)]
pub struct ModelPrice {
    pub model: String,
    pub input: f64,
    pub output: f64,
    pub cache_write: f64,
    pub cache_read: f64,
    /// 長上下文（超過門檻，通常是 200K token）的輸入與輸出單價；沒有分段計價時為 `None`。
    pub input_long: Option<f64>,
    pub output_long: Option<f64>,
}

/// 搜尋結果：最多 `limit` 筆，`total` 是符合的總數。
#[derive(Debug, Clone, PartialEq)]
pub struct PriceSearch {
    pub models: Vec<ModelPrice>,
    pub total: usize,
}

const PER_MILLION: f64 = 1_000_000.0;

/// 已排序的模型名稱。價格表載入後內容不會變，只計算一次。
pub(crate) type ModelNames = OnceLock<Vec<String>>;

impl PricingTable {
    /// 所有模型名稱（依字母排序）。
    pub fn model_names(&self) -> &[String] {
        self.names.get_or_init(|| model_names(&self.map))
    }

    /// 搜尋模型：以空白分開的每個關鍵字都要出現在名稱中（不分大小寫）。空字串列出全部。
    /// 排序：名稱以第一個關鍵字開頭的優先，其次是沒有供應商前綴（`/`、`.`）的名稱，同組依字母排序。
    pub fn search(&self, query: &str, limit: usize) -> PriceSearch {
        let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut matched: Vec<(u8, &String)> = self
            .model_names()
            .iter()
            .filter_map(|name| {
                let lower = name.to_lowercase();
                terms
                    .iter()
                    .all(|t| lower.contains(t.as_str()))
                    .then(|| (rank(&lower, terms.first()), name))
            })
            .collect();
        // model_names 已依字母排序；穩定排序保留同組內的順序。
        matched.sort_by_key(|(r, _)| *r);
        let total = matched.len();
        let models = matched
            .into_iter()
            .filter_map(|(_, name)| {
                let p = self.map.find_exact(name)?;
                Some(ModelPrice {
                    model: name.clone(),
                    input: p.input * PER_MILLION,
                    output: p.output * PER_MILLION,
                    cache_write: p.cache_creation_input_token_cost() * PER_MILLION,
                    cache_read: p.cache_read * PER_MILLION,
                    input_long: p.input_above_200k.map(|v| v * PER_MILLION),
                    output_long: p.output_above_200k.map(|v| v * PER_MILLION),
                })
            })
            .take(limit)
            .collect();
        PriceSearch { models, total }
    }
}

fn rank(lower: &str, first: Option<&String>) -> u8 {
    if first.is_some_and(|t| lower.starts_with(t.as_str())) {
        0
    } else if !lower.contains('/') && !lower.contains('.') {
        1
    } else {
        2
    }
}

/// ccusage 的 `PricingMap` 沒有公開列舉模型的方法，從 Debug 輸出取出 `entries` 的鍵。
/// 只取 `"名稱": Pricing {` 形式的項目，其他欄位（覆寫、上下文長度）不會符合。
fn model_names(map: &PricingMap) -> Vec<String> {
    let debug = format!("{map:?}");
    let Some(start) = debug.find("entries: {") else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut rest = &debug[start..];
    while let Some(pos) = rest.find("\": Pricing {") {
        let before = &rest[..pos];
        if let Some(open) = before.rfind('"') {
            let name = &before[open + 1..];
            if !name.is_empty() && !name.contains('\\') {
                names.push(name.to_string());
            }
        }
        rest = &rest[pos + 1..];
    }
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_table_lists_known_models() {
        let table = PricingTable::embedded();
        let names = table.model_names();
        assert!(names.len() > 100, "only {} models", names.len());
        assert!(names.windows(2).all(|w| w[0] < w[1]));
        assert!(names.iter().any(|n| n == "claude-sonnet-4-5"));
    }

    #[test]
    fn search_matches_all_terms_and_converts_units() {
        let table = PricingTable::embedded();
        let found = table.search("SONNET 4-5", 1000);
        assert!(found.total > 0);
        assert_eq!(found.total, found.models.len());
        assert!(found.models.iter().all(|m| {
            let n = m.model.to_lowercase();
            n.contains("sonnet") && n.contains("4-5")
        }));
        let sonnet = found
            .models
            .iter()
            .find(|m| m.model == "claude-sonnet-4-5")
            .expect("claude-sonnet-4-5");
        // Claude Sonnet 4.5：輸入 $3、輸出 $15 每百萬 token。
        assert!((sonnet.input - 3.0).abs() < 1e-9, "{}", sonnet.input);
        assert!((sonnet.output - 15.0).abs() < 1e-9, "{}", sonnet.output);
    }

    #[test]
    fn search_limits_results_but_counts_all() {
        let table = PricingTable::embedded();
        let all = table.search("", 5);
        assert_eq!(all.models.len(), 5);
        assert!(all.total > 5);
        assert_eq!(table.search("no-such-model-xyz", 5).total, 0);
    }

    #[test]
    fn search_ranks_plain_names_first() {
        let table = PricingTable::embedded();
        let found = table.search("claude sonnet", 1000);
        let first_prefixed = found
            .models
            .iter()
            .position(|m| !m.model.starts_with("claude"))
            .unwrap_or(found.models.len());
        assert!(first_prefixed > 0);
        assert!(
            found.models[first_prefixed..]
                .iter()
                .all(|m| !m.model.starts_with("claude"))
        );
    }
}
