//! 匯出用的表格：欄位與原始數值，不含任何顯示格式。

use jiff::civil::{Date, DateTime};
use jiff::{Timestamp, tz::TimeZone};
use what_core::UsageTotals;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Empty,
    Text(String),
    Int(u64),
    Usd(f64),
    Date(Date),
    Time(DateTime),
}

impl Value {
    pub fn text(s: impl Into<String>) -> Self {
        Value::Text(s.into())
    }

    pub fn local(t: Timestamp, tz: &TimeZone) -> Self {
        Value::Time(t.to_zoned(tz.clone()).datetime())
    }

    /// 只在成立時寫「yes」。
    pub fn flag(on: bool) -> Self {
        if on { Value::text("yes") } else { Value::Empty }
    }
}

/// 欄位名稱：CSV 固定用 `id`，Excel 依介面語言用 `en` 或 `zh`。
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub id: String,
    pub en: String,
    pub zh: String,
}

pub fn col(id: &str, en: &str, zh: &str) -> Column {
    Column {
        id: id.into(),
        en: en.into(),
        zh: zh.into(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Excel 的工作表名稱（英文、中文），最長 31 個字。
    pub en: &'static str,
    pub zh: &'static str,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
}

impl Table {
    /// 依 `order`（原本的列索引）重新排列，讓檔案和畫面的排序一致。
    pub fn reorder(&mut self, order: &[usize]) {
        if order.len() == self.rows.len() {
            self.rows = order
                .iter()
                .filter_map(|i| self.rows.get(*i).cloned())
                .collect();
        }
    }
}

/// 每張用量表最後共用的欄位；順序同 [`total_values`]。
pub fn total_columns() -> Vec<Column> {
    vec![
        col("requests", "Requests", "請求"),
        col("input_tokens", "Input", "輸入"),
        col("output_tokens", "Output", "輸出"),
        col("cache_write_tokens", "Cache write", "快取寫入"),
        col("cache_read_tokens", "Cache read", "快取讀取"),
        col("total_tokens", "Total tokens", "總 Token"),
        col("cost_usd", "Cost (USD)", "費用（USD）"),
    ]
}

pub fn total_values(t: &UsageTotals) -> Vec<Value> {
    vec![
        Value::Int(t.requests),
        Value::Int(t.tokens.input),
        Value::Int(t.tokens.output),
        Value::Int(t.tokens.cache_creation),
        Value::Int(t.tokens.cache_read),
        Value::Int(t.tokens.total()),
        Value::Usd(t.cost_usd),
    ]
}

/// 把幾段欄位或數值接成一列。
pub fn row<T>(parts: impl IntoIterator<Item = Vec<T>>) -> Vec<T> {
    parts.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reorder_follows_the_screen_and_ignores_mismatches() {
        let mut t = Table {
            en: "T",
            zh: "T",
            columns: vec![],
            rows: vec![vec![Value::Int(0)], vec![Value::Int(1)]],
        };
        t.reorder(&[1, 0]);
        assert_eq!(t.rows[0], [Value::Int(1)]);
        t.reorder(&[0]);
        assert_eq!(t.rows.len(), 2);
    }

    #[test]
    fn total_columns_match_values() {
        assert_eq!(
            total_columns().len(),
            total_values(&UsageTotals::default()).len()
        );
    }
}
