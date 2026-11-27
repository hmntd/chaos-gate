use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{Request, header};
use clap::{Parser, Subcommand};
use http_body_util::BodyExt;

use crate::config::{ChaosFileConfig, GatewayConfig};
use crate::slo::SloPolicy;
use crate::state::create_client;
use crate::storage::Storage;

const DEFAULT_CONFIG_PATH: &str = "chaos.yaml";
const DEFAULT_DB_PATH: &str = "chaos-gate.db";

#[derive(Parser, Debug)]
#[command(
    name = "chaos-gate",
    about = "Edge-cached feature flag and chaos proxy"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    /// Upstream target base URL (e.g. http://127.0.0.1:8080)
    #[arg(long, default_value = "http://127.0.0.1:8080")]
    pub upstream: String,

    /// Address to listen on
    #[arg(long, default_value = "0.0.0.0:3000")]
    pub listen: SocketAddr,

    /// Path to declarative YAML config (auto-loads ./chaos.yaml if present)
    #[arg(long)]
    pub config: Option<PathBuf>,

    /// Path to the local SQLite database file (also reads CHAOS_GATE_DB_PATH)
    #[arg(long)]
    pub db_path: Option<String>,

    /// Optional bearer token protecting /_chaos/api/* (also reads CHAOS_GATE_ADMIN_TOKEN)
    #[arg(long)]
    pub admin_token: Option<String>,

    /// Spin up a built-in mock upstream and generate realistic demo traffic
    #[arg(long, default_value_t = false)]
    pub demo: bool,

    /// Headless CI scanner duration (e.g. 60s, 2m). Exits 1 if any SLO trips.
    #[arg(long)]
    pub ci_scan: Option<String>,

    /// Output path for the JSON resilience report in --ci-scan mode
    #[arg(long, default_value = "chaos-report.json")]
    pub report_json: PathBuf,

    /// Output path for the Markdown resilience report in --ci-scan mode
    #[arg(long, default_value = "chaos-report.md")]
    pub report_md: PathBuf,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Control demo traffic on a running chaos-gate instance
    Demo {
        #[command(subcommand)]
        action: DemoAction,
    },
}

#[derive(Subcommand, Debug)]
pub enum DemoAction {
    /// Start demo traffic generation on a running instance
    Start {
        /// Base URL of the running chaos-gate instance
        #[arg(long, default_value = "http://127.0.0.1:3000")]
        url: String,
        /// Optional admin bearer token (also reads CHAOS_GATE_ADMIN_TOKEN)
        #[arg(long)]
        token: Option<String>,
    },
    /// Stop demo traffic generation on a running instance
    Stop {
        /// Base URL of the running chaos-gate instance
        #[arg(long, default_value = "http://127.0.0.1:3000")]
        url: String,
        /// Optional admin bearer token (also reads CHAOS_GATE_ADMIN_TOKEN)
        #[arg(long)]
        token: Option<String>,
    },
}

impl Cli {
    pub fn resolve_db_path(&self) -> String {
        self.db_path
            .clone()
            .or_else(|| std::env::var("CHAOS_GATE_DB_PATH").ok())
            .unwrap_or_else(|| DEFAULT_DB_PATH.to_string())
    }

    pub fn resolve_admin_token(&self) -> Option<String> {
        self.admin_token
            .clone()
            .or_else(|| std::env::var("CHAOS_GATE_ADMIN_TOKEN").ok())
    }
}

pub async fn send_demo_command(
    base_url: &str,
    action: &str,
    token: Option<String>,
) -> Result<(), String> {
    let client = create_client();
    let target = format!(
        "{}/_chaos/api/demo/{}",
        base_url.trim_end_matches('/'),
        action
    );
    let mut builder = Request::builder().method("POST").uri(&target);
    let resolved_token = token.or_else(|| std::env::var("CHAOS_GATE_ADMIN_TOKEN").ok());
    if let Some(tok) = resolved_token.filter(|t| !t.trim().is_empty()) {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {}", tok.trim()));
    }
    let req = builder
        .body(Body::empty())
        .map_err(|e| format!("invalid target URL '{target}': {e}"))?;

    let resp = client
        .request(req)
        .await
        .map_err(|e| format!("failed to reach {target}: {e}"))?;

    let status = resp.status();
    let body = resp
        .into_body()
        .collect()
        .await
        .map(|b| String::from_utf8_lossy(&b.to_bytes()).to_string())
        .unwrap_or_default();
    println!("{status}: {body}");
    Ok(())
}

pub async fn load_initial_config(
    explicit_path: Option<&Path>,
    demo: bool,
    storage: &Storage,
) -> Result<(GatewayConfig, SloPolicy), String> {
    let yaml_source = match explicit_path {
        Some(path) => Some((path.to_path_buf(), ChaosFileConfig::from_yaml_file(path)?)),
        None => {
            let default_path = Path::new(DEFAULT_CONFIG_PATH);
            if default_path.exists() {
                Some((
                    default_path.to_path_buf(),
                    ChaosFileConfig::from_yaml_file(default_path)?,
                ))
            } else {
                None
            }
        }
    };

    if let Some((path, yaml_cfg)) = yaml_source {
        println!("Loaded declarative config from {}", path.display());
        let (gw_cfg, slo_opt) = yaml_cfg.into_parts();
        gw_cfg.validate().map_err(str::to_string)?;
        let slo = slo_opt.unwrap_or_default();
        slo.validate().map_err(str::to_string)?;
        let _ = storage.save_config(&gw_cfg).await;
        return Ok((gw_cfg, slo));
    }

    let cfg = storage.latest_config().await.unwrap_or_else(|| {
        if demo {
            GatewayConfig::demo_default()
        } else {
            GatewayConfig::default()
        }
    });
    Ok((cfg, SloPolicy::default()))
}
