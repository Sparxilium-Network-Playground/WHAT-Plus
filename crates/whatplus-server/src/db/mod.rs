//! SQLite 存取。所有 SQL 集中在這個模組底下。
//!
//! daemon 與 admin TUI 是兩個 process，各自開一個連線；以 WAL、busy_timeout 與
//! `BEGIN IMMEDIATE` 避免寫入衝突。設定變更經 [`Store::mutate`]，daemon 輪詢 revision 重新載入。

mod diagnostics;
mod keys;
mod network;
mod records;
mod reports;
pub mod runtime;
pub mod settings;
pub mod sql;

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use anyhow::{Context, Result, bail};

pub use keys::{AuthKey, NewKey};
pub use records::StoredRecord;
use sql::Conn;

/// 資料庫 schema 版本（`PRAGMA user_version`）。變更 schema 時加一並寫升級步驟。
pub const SCHEMA_VERSION: i64 = 3;

pub struct Store {
    conn: Mutex<Conn>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
        {
            bail!("database directory {} does not exist", parent.display());
        }
        let conn = Conn::open(path).with_context(|| {
            format!(
                "cannot open database {} (is the directory writable?)",
                path.display()
            )
        })?;
        let store = Self::init(conn)?;
        restrict_permissions(path);
        Ok(store)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Conn::open_in_memory()?)
    }

    fn init(mut conn: Conn) -> Result<Self> {
        conn.set_busy_timeout(5000)?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        let version: i64 = conn
            .query_row("PRAGMA user_version", &[], |r| r.get(0))?
            .unwrap_or(0);
        if version > SCHEMA_VERSION {
            bail!(
                "database schema version {version} is newer than this build ({SCHEMA_VERSION}); \
                 upgrade the server instead of downgrading"
            );
        }
        migrate(&conn, version)?;
        conn.execute_batch(include_str!("schema.sql"))?;
        conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Conn> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// 修改設定：在單一 transaction 內執行 `f` 並把 revision 加一；失敗則全部 rollback。
    pub fn mutate<T>(&self, f: impl FnOnce(&Conn) -> Result<T>) -> Result<T> {
        self.lock().transaction(true, |tx| {
            let value = f(tx)?;
            tx.execute(
                "UPDATE configuration_state SET revision = revision + 1 WHERE id = 1",
                &[],
            )?;
            Ok(value)
        })
    }

    pub fn revision(&self) -> Result<i64> {
        Ok(self
            .lock()
            .query_row(
                "SELECT revision FROM configuration_state WHERE id = 1",
                &[],
                |r| r.get(0),
            )?
            .unwrap_or(0))
    }
}

/// 舊版資料庫的升級步驟。新資料庫（version 0）由 schema.sql 直接建立最新結構。
fn migrate(conn: &Conn, version: i64) -> Result<()> {
    if version == 1 {
        conn.execute_batch("ALTER TABLE usage_record ADD COLUMN pricing_json TEXT;")?;
    }
    if (1..3).contains(&version) {
        // 版本 3：連線入口與用戶端版本。
        add_column(conn, "key_activity", "last_seen_entry", "TEXT")?;
        add_column(conn, "key_activity", "last_client", "TEXT")?;
    }
    Ok(())
}

/// 資料表存在且還沒有這個欄位時才新增（資料表不存在時由 schema.sql 建立完整結構）。
fn add_column(conn: &Conn, table: &str, column: &str, kind: &str) -> Result<()> {
    let columns: Vec<String> = conn.query_map(
        &format!("SELECT name FROM pragma_table_info('{table}')"),
        &[],
        |r| r.get(0),
    )?;
    if !columns.is_empty() && !columns.iter().any(|c| c == column) {
        conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind};"))?;
    }
    Ok(())
}

pub(crate) fn now_rfc3339() -> String {
    let now = jiff::Timestamp::now();
    now.round(jiff::Unit::Second).unwrap_or(now).to_string()
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// 版本 1 的資料庫（沒有 pricing_json 欄位）升級後，舊紀錄保留、新欄位可用。
    #[test]
    fn upgrades_version_1_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        {
            let conn = Conn::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE usage_record (
                    agent_id INTEGER NOT NULL, record_key TEXT NOT NULL, ts_ms INTEGER NOT NULL,
                    source TEXT NOT NULL, model TEXT NOT NULL, project TEXT NOT NULL,
                    session_id TEXT NOT NULL, input INTEGER NOT NULL, output INTEGER NOT NULL,
                    cache_creation INTEGER NOT NULL, cache_read INTEGER NOT NULL,
                    reasoning INTEGER NOT NULL, cost_usd REAL NOT NULL,
                    pricing_missing INTEGER NOT NULL, PRIMARY KEY (agent_id, record_key));
                 INSERT INTO usage_record VALUES (1, 'k', 0, 'codex', 'gpt-5', 'p', 's',
                    1, 1, 0, 0, 0, 1.5, 0);
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(store.pricing_counts().unwrap(), (0, 1));
        // 再開一次不會重複升級。
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.pricing_counts().unwrap(), (0, 1));
    }

    /// 版本 2 的 key_activity 沒有入口與用戶端欄位；升級後保留舊資料並可寫入新欄位。
    #[test]
    fn upgrades_version_2_key_activity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v2.db");
        {
            let conn = Conn::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE key_activity (key_id INTEGER PRIMARY KEY, last_seen_at TEXT,
                    last_seen_ip TEXT);
                 INSERT INTO key_activity VALUES (7, '2026-12-01T00:00:00Z', '10.0.0.2');
                 PRAGMA user_version = 2;",
            )
            .unwrap();
        }
        let store = Store::open(&path).unwrap();
        store
            .record_activity(7, "203.0.113.9", whatplus_proto::ConnectionEntry::WebSocket)
            .unwrap();
        store.record_client(7, "whatplus-agent/9.9.9").unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        let (entry, client): (Option<String>, Option<String>) = store
            .lock()
            .query_row(
                "SELECT last_seen_entry, last_client FROM key_activity WHERE key_id = 7",
                &[],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
            .unwrap();
        assert_eq!(entry.as_deref(), Some("websocket"));
        assert_eq!(client.as_deref(), Some("whatplus-agent/9.9.9"));
    }
}
