//! 由管理客戶端修改的伺服器設定（server_setting，value 為 JSON）。

use anyhow::Result;
use serde::{Serialize, de::DeserializeOwned};

use super::{Store, now_rfc3339};
use crate::params;

/// 價格表自動更新設定（`whatplus_proto::PricingSettings`）。
pub const PRICING: &str = "pricing";

impl Store {
    /// 讀取設定；沒有設定或格式不符時回傳 `None`。
    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let value: Option<String> = self.lock().query_row(
            "SELECT value FROM server_setting WHERE key = ?",
            params![key],
            |r| r.get(0),
        )?;
        Ok(value.and_then(|v| serde_json::from_str(&v).ok()))
    }

    /// 設定最後一次修改的時間（RFC 3339）。
    pub fn setting_updated_at(&self, key: &str) -> Result<Option<String>> {
        self.lock().query_row(
            "SELECT updated_at FROM server_setting WHERE key = ?",
            params![key],
            |r| r.get(0),
        )
    }

    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let json = serde_json::to_string(value)?;
        self.lock().execute(
            "INSERT INTO server_setting (key, value, updated_at) VALUES (?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, json, now_rfc3339()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whatplus_proto::PricingSettings;

    #[test]
    fn round_trip() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.setting::<PricingSettings>(PRICING).unwrap(), None);
        let s = PricingSettings {
            auto_update: true,
            hour: 3,
            minute: 30,
        };
        store.set_setting(PRICING, &s).unwrap();
        assert_eq!(store.setting(PRICING).unwrap(), Some(s));
        assert!(store.setting_updated_at(PRICING).unwrap().is_some());
    }
}
