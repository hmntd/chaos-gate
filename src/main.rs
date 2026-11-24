use std::net::SocketAddr;

use axum::body::Body;
use axum::http::Request;
use clap::{Parser, Subcommand};
use http_body_util::BodyExt;

use chaos_gate::app::build_router;
use chaos_gate::config::{ChaosRule, FeatureFlag, GatewayConfig};
use chaos_gate::demo::start_demo_upstream;
use chaos_gate::slo::{SloPolicy, spawn_slo_ticker};
use chaos_gate::state::{AppState, create_client};
use chaos_gate::storage::Storage;

#[derive(Parser, Debug)]
#[command(
    name = "chaos-gate",
    about = "Edge-cached feature flag and chaos proxy"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Upstream target base URL (e.g. http://127.0.0.1:8080)
    #[arg(long, default_value = "http://127.0.0.1:8080")]
    upstream: String,

    /// Address to listen on
    #[arg(long, default_value = "0.0.0.0:3000")]
    listen: SocketAddr,

    /// Spin up a built-in mock upstream and generate realistic demo traffic
    #[arg(long, default_value_t = false)]
    demo: bool,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Control demo traffic on a running chaos-gate instance
    Demo {
        #[command(subcommand)]
        action: DemoAction,
    },
}

#[derive(Subcommand, Debug)]
enum DemoAction {
    /// Start demo traffic generation on a running instance
    Start {
        /// Base URL of the running chaos-gate instance
        #[arg(long, default_value = "http://127.0.0.1:3000")]
        url: String,
    },
    /// Stop demo traffic generation on a running instance
    Stop {
        /// Base URL of the running chaos-gate instance
        #[arg(long, default_value = "http://127.0.0.1:3000")]
        url: String,
    },
}

async fn send_demo_command(base_url: &str, action: &str) {
    let client = create_client();
    let target = format!(
        "{}/_chaos/api/demo/{}",
        base_url.trim_end_matches('/'),
        action
    );
    let req = Request::builder()
        .method("POST")
        .uri(&target)
        .body(Body::empty())
        .expect("invalid target URL");

    match client.request(req).await {
        Ok(resp) => {
            let status = resp.status();
            let body = resp
                .into_body()
                .collect()
                .await
                .map(|b| String::from_utf8_lossy(&b.to_bytes()).to_string())
                .unwrap_or_default();
            println!("{status}: {body}");
        }
        Err(err) => {
            eprintln!("failed to reach {target}: {err}");
            std::process::exit(1);
        }
    }
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    if let Some(Commands::Demo { action }) = cli.command {
        match action {
            DemoAction::Start { url } => send_demo_command(&url, "start").await,
            DemoAction::Stop { url } => send_demo_command(&url, "stop").await,
        }
        return;
    }

    let storage = Storage::open("chaos-gate.db").expect("failed to open chaos-gate.db");

    let upstream = if cli.demo {
        let demo_addr = start_demo_upstream().await;
        format!("http://{demo_addr}")
    } else {
        cli.upstream.clone()
    };

    let initial_config = storage.latest_config().unwrap_or_else(|| {
        if cli.demo {
            GatewayConfig {
                flags: vec![FeatureFlag {
                    key: "new-checkout-v2".to_string(),
                    enabled: true,
                    rollout_percentage: 50.0,
                    target_key: None,
                }],
                chaos_rules: vec![ChaosRule {
                    route_prefix: "/api/checkout".to_string(),
                    fixed_delay_ms: 150,
                    jitter_range_ms: (10, 50),
                    http_status_override: None,
                    failure_rate: 0.0,
                }],
            }
        } else {
            GatewayConfig::default()
        }
    });

    let state = AppState::with_storage(
        upstream.clone(),
        initial_config,
        SloPolicy::default(),
        storage,
    );
    let _slo_handle = spawn_slo_ticker(state.clone());

    let listener = tokio::net::TcpListener::bind(cli.listen)
        .await
        .expect("failed to bind listen address");
    let local_addr = listener.local_addr().expect("failed to read local addr");
    let _ = state.listen_addr.set(local_addr);

    if cli.demo {
        state.demo.start(local_addr).await;
        println!(
            "chaos-gate [DEMO MODE] listening on http://{} -> mock upstream {}",
            local_addr, upstream
        );
        println!("Open dashboard at http://{}/_chaos", local_addr);
    } else {
        println!(
            "chaos-gate listening on {} -> upstream {}",
            local_addr, upstream
        );
    }

    let app = build_router(state);
    axum::serve(listener, app)
        .await
        .expect("server exited with error");
}
