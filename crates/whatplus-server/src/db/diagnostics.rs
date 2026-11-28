//! 除錯資料：每台機器、每個來源與模型的紀錄統計。

use anyhow::Result;

use super::Store;

/// 一個（機器, 來源, 模型）的紀錄統計。
#[derive(Debug, Clone, PartialEq)]
pub struct UsageBreakdown {
    pub agent: String,
    pub source: String,
    pub model: String,
    pub records: i64,
    /// 舊版來源端上傳、沿用來源端費用的紀錄數。
    pub legacy: i64,
    /// 價格表找不到模型（費用為 0）的紀錄數。
    pub missing: i64,
    pub cost_usd: f64,
    pub last_ts_ms: i64,
}

impl Store {
    pub fn usage_breakdown(&self) -> Result<Vec<UsageBreakdown>> {
        self.lock().query_map(
            "SELECT k.name, r.source, r.model, COUNT(*),
                    COUNT(*) - COUNT(r.pricing_json), SUM(r.pricing_missing),
                    SUM(r.cost_usd), MAX(r.ts_ms)
             FROM usage_record r JOIN authorized_key k ON k.id = r.agent_id
             GROUP BY k.name, r.source, r.model
             ORDER BY k.name, r.source, r.model",
            &[],
            |r| {
                Ok(UsageBreakdown {
                    agent: r.get(0)?,
                    source: r.get(1)?,
                    model: r.get(2)?,
                    records: r.get(3)?,
                    legacy: r.get(4)?,
                    missing: r.get(5)?,
                    cost_usd: r.get(6)?,
                    last_ts_ms: r.get(7)?,
                })
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::NewKey;
    use what_core::{Source, TokenCounts, UsageRecord};
    use whatplus_proto::Role;

    fn record(model: &str, ts: &str, cost: f64, missing: bool) -> UsageRecord {
        UsageRecord {
            source: Source::Antigravity,
            timestamp: ts.parse().unwrap(),
            model: model.into(),
            project: "demo".into(),
            session_id: "s1".into(),
            tokens: TokenCounts {
                input: 10,
                output: 5,
                ..Default::default()
            },
            cost_usd: cost,
            pricing_missing: missing,
            pricing: None,
        }
    }

    #[test]
    fn groups_by_agent_source_and_model() {
        let store = Store::open_in_memory().unwrap();
        let id = store
            .add_key(NewKey {
                name: "pc",
                role: Role::Agent,
                public_key: "ssh-ed25519 AAAA",
                fingerprint: "SHA256:x",
                allowed_cidrs: &[],
            })
            .unwrap();
        store
            .upsert_records(
                id,
                &[
                    record("gemini-4-hydrogen", "2026-11-01T00:00:00Z", 0.0, true),
                    record("gemini-4-hydrogen", "2026-11-02T00:00:00Z", 0.0, true),
                    record("claude-sonnet-4-6", "2026-11-01T00:00:00Z", 1.5, false),
                ],
            )
            .unwrap();
        let rows = store.usage_breakdown().unwrap();
        assert_eq!(rows.len(), 2);
        let gemini = rows
            .iter()
            .find(|r| r.model == "gemini-4-hydrogen")
            .unwrap();
        assert_eq!(gemini.agent, "pc");
        assert_eq!(gemini.source, "antigravity");
        assert_eq!((gemini.records, gemini.legacy, gemini.missing), (2, 2, 2));
        let claude = rows
            .iter()
            .find(|r| r.model == "claude-sonnet-4-6")
            .unwrap();
        assert_eq!(claude.cost_usd, 1.5);
    }
}
