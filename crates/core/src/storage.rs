use crate::error::Result;
use rusqlite::{Connection, params};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy)]
pub struct UsageRecord {
    pub count: u64,
    pub last_used_epoch: i64,
}

#[derive(Clone)]
pub struct UsageStore {
    conn: Arc<Mutex<Connection>>,
}

impl UsageStore {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        store.init_schema()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock().expect("usage store mutex poisoned");
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS usage_stats (
                result_key TEXT PRIMARY KEY,
                provider_id TEXT NOT NULL,
                launch_count INTEGER NOT NULL DEFAULT 0,
                last_used_epoch INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS recent_queries (
                query_text TEXT PRIMARY KEY,
                used_count INTEGER NOT NULL DEFAULT 1,
                last_used_epoch INTEGER NOT NULL DEFAULT 0
            );
            ",
        )?;
        Ok(())
    }

    pub fn record_activation(&self, provider_id: &str, result_id: &str) -> Result<()> {
        let key = format!("{provider_id}::{result_id}");
        let now = now_epoch_secs();
        let conn = self.conn.lock().expect("usage store mutex poisoned");
        conn.execute(
            "
            INSERT INTO usage_stats (result_key, provider_id, launch_count, last_used_epoch)
            VALUES (?1, ?2, 1, ?3)
            ON CONFLICT(result_key) DO UPDATE SET
                launch_count = launch_count + 1,
                last_used_epoch = excluded.last_used_epoch
            ",
            params![key, provider_id, now],
        )?;
        Ok(())
    }

    pub fn record_query(&self, query: &str) -> Result<()> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let now = now_epoch_secs();
        let conn = self.conn.lock().expect("usage store mutex poisoned");
        conn.execute(
            "
            INSERT INTO recent_queries (query_text, used_count, last_used_epoch)
            VALUES (?1, 1, ?2)
            ON CONFLICT(query_text) DO UPDATE SET
                used_count = used_count + 1,
                last_used_epoch = excluded.last_used_epoch
            ",
            params![trimmed, now],
        )?;
        Ok(())
    }

    pub fn snapshot_usage(&self) -> Result<HashMap<String, UsageRecord>> {
        let conn = self.conn.lock().expect("usage store mutex poisoned");
        let mut stmt =
            conn.prepare("SELECT result_key, launch_count, last_used_epoch FROM usage_stats")?;
        let rows = stmt.query_map([], |row| {
            let key: String = row.get(0)?;
            let count: i64 = row.get(1)?;
            let last_used_epoch: i64 = row.get(2)?;
            Ok((
                key,
                UsageRecord {
                    count: count.max(0) as u64,
                    last_used_epoch,
                },
            ))
        })?;

        let mut map = HashMap::new();
        for item in rows {
            let (k, v) = item?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn compute_usage_boost(record: UsageRecord, now_epoch: i64) -> f64 {
        let freq_boost = ((record.count as f64) + 1.0).ln() * 35.0;
        let age_hours = ((now_epoch - record.last_used_epoch).max(0) as f64) / 3600.0;
        let recency_boost = 25.0 / (1.0 + age_hours / 24.0);
        freq_boost + recency_boost
    }
}

pub fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_reads_usage() {
        let store = UsageStore::open_in_memory().expect("open in-memory db");
        store
            .record_activation("apps", "firefox.desktop")
            .expect("record 1");
        store
            .record_activation("apps", "firefox.desktop")
            .expect("record 2");
        let snap = store.snapshot_usage().expect("snapshot");
        let rec = snap.get("apps::firefox.desktop").expect("entry exists");
        assert_eq!(rec.count, 2);
        assert!(UsageStore::compute_usage_boost(*rec, now_epoch_secs()) > 40.0);
    }
}
