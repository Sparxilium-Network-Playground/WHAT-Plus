//! 客戶端最近的動作（請求、結果、狀態列訊息）留在記憶體中，供「匯出除錯記錄」使用。不寫檔。

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use whatplus_proto::Request;

const MAX_LINES: usize = 1000;

static LINES: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();

fn lines() -> &'static Mutex<VecDeque<String>> {
    LINES.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_LINES)))
}

/// 記錄一行（自動加上本地時間）。
pub fn record(level: &str, message: &str) {
    let now = jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S%.3f");
    let line = format!("{now} {level:<5} {}", message.replace('\n', " | "));
    let mut buf = lines().lock().unwrap_or_else(|p| p.into_inner());
    if buf.len() == MAX_LINES {
        buf.pop_front();
    }
    buf.push_back(line);
}

/// 所有保留的行（由舊到新）。
pub fn all() -> Vec<String> {
    lines()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .cloned()
        .collect()
}

/// 請求的種類（協定 JSON 的 `type`），不含內容，避免把金鑰等資料寫進記錄。
pub fn request_kind(req: &Request) -> String {
    serde_json::to_value(req)
        .ok()
        .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(str::to_string))
        .unwrap_or_else(|| "unknown".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_lines_and_request_kinds() {
        record("INFO", "first\nsecond");
        assert!(all().last().unwrap().ends_with("first | second"));
        assert_eq!(request_kind(&Request::GetPricing), "get_pricing");
        assert_eq!(
            request_kind(&Request::SearchPrices { query: "x".into() }),
            "search_prices"
        );
    }
}
