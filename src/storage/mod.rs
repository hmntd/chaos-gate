mod history;
mod reports;

use std::path::Path;

use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbErr};
use serde::{Deserialize, Serialize};

use crate::config::GatewayConfig;

const SCHEMA_SQL: &str = "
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
";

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
    pub(crate) db: DatabaseConnection,
}

impl Storage {
    pub async fn open(path: &str) -> Result<Self, DbErr> {
        if let Some(parent) = Path::new(path).parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(parent);
        }

        let url = format!("sqlite://{path}?mode=rwc");
        let mut opts = ConnectOptions::new(url);
        opts.sqlx_logging(false);
        let db = Database::connect(opts).await?;
        Self::init(db, true).await
    }

    pub async fn open_in_memory() -> Result<Self, DbErr> {
        let mut opts = ConnectOptions::new("sqlite::memory:");
        opts.max_connections(1)
            .min_connections(1)
            .sqlx_logging(false);
        let db = Database::connect(opts).await?;
        Self::init(db, false).await
    }

    async fn init(db: DatabaseConnection, enable_wal: bool) -> Result<Self, DbErr> {
        if enable_wal {
            db.execute_unprepared(
                "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;",
            )
            .await?;
        }
        db.execute_unprepared(SCHEMA_SQL).await?;
        Ok(Self { db })
    }
}
