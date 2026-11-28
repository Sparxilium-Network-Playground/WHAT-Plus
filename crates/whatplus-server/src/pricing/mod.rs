//! 伺服器計價：保存目前的價格表、更新價格表、重新計算所有紀錄的費用。
//!
//! - 啟動時載入內建價格表，`/data/pricing/` 有下載過的版本則使用下載版。
//! - 價格表換了（伺服器升級或下載新版）就重新計算所有附有計價資料的紀錄。
//! - 只有管理客戶端按「立即更新」或開啟每日自動更新時才會連到價格表網站。

pub mod auto;

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use anyhow::{Result, anyhow};
use what_core::UsageRecord;
use what_pricing::{PricingOrigin, PricingTable};

use crate::db::{Store, now_rfc3339, runtime};

pub struct Pricing {
    dir: PathBuf,
    table: RwLock<Arc<PricingTable>>,
    /// 同一時間只允許一個更新。
    updating: tokio::sync::Mutex<()>,
}

/// 價格表的識別字串，用來判斷是否需要重新計價。
fn table_id(table: &PricingTable) -> String {
    match table.origin() {
        // 伺服器程式附帶的快照可能在同一個版本號內更新，所以加上內容雜湊。
        PricingOrigin::Embedded => format!(
            "built-in:{}:{}",
            env!("CARGO_PKG_VERSION"),
            what_pricing::embedded_snapshot_id()
        ),
        PricingOrigin::Updated { fetched_at, .. } => format!("downloaded:{fetched_at}"),
    }
}

/// 給 TUI 與 log 看的說明。
pub fn describe(origin: &PricingOrigin) -> String {
    match origin {
        PricingOrigin::Embedded => "built-in price list".into(),
        PricingOrigin::Updated { fetched_at, models } => {
            format!("downloaded {fetched_at} ({models} models)")
        }
    }
}

impl Pricing {
    /// `dir` 放下載的價格表；不存在時第一次更新會建立。
    pub fn load(dir: &Path) -> Self {
        let table = PricingTable::load(dir);
        Self {
            dir: dir.to_path_buf(),
            table: RwLock::new(Arc::new(table)),
            updating: tokio::sync::Mutex::new(()),
        }
    }

    pub fn table(&self) -> Arc<PricingTable> {
        self.table.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// 用目前的價格表計算上傳紀錄的費用。舊版來源端的紀錄沒有計價資料，保留它算好的費用。
    pub fn price_records(&self, records: &mut [UsageRecord]) {
        let table = self.table();
        for record in records {
            table.apply(record);
        }
    }

    /// 價格表與上次計價時不同時，重新計算所有紀錄。啟動時呼叫。
    pub async fn reprice_if_changed(&self, store: &Arc<Store>) -> Result<()> {
        let table = self.table();
        store.runtime_set(runtime::PRICING_SOURCE, &describe(table.origin()))?;
        let id = table_id(&table);
        if store.runtime_get(runtime::PRICING_TABLE_ID)?.as_deref() == Some(id.as_str()) {
            return Ok(());
        }
        let n = reprice(store, table).await?;
        store.runtime_set(runtime::PRICING_TABLE_ID, &id)?;
        tracing::info!("price list changed; recalculated {n} records");
        Ok(())
    }

    /// 下載最新價格表、換上新表並重新計算所有紀錄。回傳結果說明（英文）。
    pub async fn update(&self, store: &Arc<Store>) -> Result<String> {
        let _guard = self
            .updating
            .try_lock()
            .map_err(|_| anyhow!("a price update is already running"))?;
        store.runtime_set(runtime::PRICING_LAST_ATTEMPT_AT, &now_rfc3339())?;
        let dir = self.dir.clone();
        let fetched =
            tokio::task::spawn_blocking(move || what_pricing::fetch_update(&dir).map(|_| dir))
                .await?;
        let result = match fetched {
            Ok(dir) => {
                let table = Arc::new(PricingTable::load(&dir));
                *self.table.write().unwrap_or_else(|p| p.into_inner()) = table.clone();
                store.runtime_set(runtime::PRICING_SOURCE, &describe(table.origin()))?;
                let id = table_id(&table);
                let n = reprice(store, table).await?;
                store.runtime_set(runtime::PRICING_TABLE_ID, &id)?;
                Ok(format!("updated; recalculated {n} records"))
            }
            Err(e) => Err(e),
        };
        let text = match &result {
            Ok(s) => s.clone(),
            Err(e) => format!("FAILED {e:#}"),
        };
        store.runtime_set(runtime::PRICING_LAST_RESULT, &text)?;
        result
    }
}

async fn reprice(store: &Arc<Store>, table: Arc<PricingTable>) -> Result<usize> {
    let store = store.clone();
    tokio::task::spawn_blocking(move || {
        store.reprice_all(|input, ts| {
            let p = table.price(input, ts);
            (p.cost_usd, p.pricing_missing)
        })
    })
    .await?
}
