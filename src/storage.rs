use std::sync::{Arc, Mutex};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::config::GatewayConfig;
use crate::slo::TripEvent;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleHistoryEntry {
    pub id: i64,
    pub config: GatewayConfig,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub id: i64,
    pub route: String,
    pub error_rate: f64,
    pub p95_ms: f64,
    pub reason: String,
    pub created_at: String,
}

#[derive(Clone)]
pub struct Storage {
    conn: Arc<Mutex<Connection>>,
}

impl Storage {
    pub fn open(path: &str) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS rule_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                config_json TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS scan_reports (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                route TEXT NOT NULL,
                error_rate REAL NOT NULL,
                p95_ms REAL NOT NULL,
                reason TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            ",
        )?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn save_config(&self, config: &GatewayConfig) -> rusqlite::Result<()> {
        let json = serde_json::to_string(config).unwrap_or_else(|_| "{}".to_string());
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        conn.execute(
            "INSERT INTO rule_history (config_json) VALUES (?1)",
            params![json],
        )?;
        Ok(())
    }

    pub fn latest_config(&self) -> Option<GatewayConfig> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let mut stmt = conn
            .prepare("SELECT config_json FROM rule_history ORDER BY id DESC LIMIT 1")
            .ok()?;
        let json: String = stmt.query_row([], |row| row.get(0)).ok()?;
        serde_json::from_str(&json).ok()
    }

    pub fn list_history(&self, limit: usize) -> Vec<RuleHistoryEntry> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, config_json, created_at FROM rule_history ORDER BY id DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![limit as i64], |row| {
            let id: i64 = row.get(0)?;
            let json: String = row.get(1)?;
            let created_at: String = row.get(2)?;
            Ok((id, json, created_at))
        }) else {
            return Vec::new();
        };

        rows.filter_map(Result::ok)
            .filter_map(|(id, json, created_at)| {
                serde_json::from_str::<GatewayConfig>(&json)
                    .ok()
                    .map(|config| RuleHistoryEntry {
                        id,
                        config,
                        created_at,
                    })
            })
            .collect()
    }

    pub fn save_scan_report(&self, event: &TripEvent) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        conn.execute(
            "INSERT INTO scan_reports (route, error_rate, p95_ms, reason) VALUES (?1, ?2, ?3, ?4)",
            params![event.route, event.error_rate, event.p95_ms, event.reason],
        )?;
        Ok(())
    }

    pub fn list_scan_reports(&self, limit: usize) -> Vec<ScanReport> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, route, error_rate, p95_ms, reason, created_at FROM scan_reports ORDER BY id DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![limit as i64], |row| {
            Ok(ScanReport {
                id: row.get(0)?,
                route: row.get(1)?,
                error_rate: row.get(2)?,
                p95_ms: row.get(3)?,
                reason: row.get(4)?,
                created_at: row.get(5)?,
            })
        }) else {
            return Vec::new();
        };

        rows.filter_map(Result::ok).collect()
    }
}
