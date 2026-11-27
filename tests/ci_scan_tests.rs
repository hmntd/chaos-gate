use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;

use chaos_gate::app::build_router;
use chaos_gate::ci_scan::{CiScanReport, parse_duration, run_ci_scan};
use chaos_gate::config::{FeatureFlag, GatewayConfig};
use chaos_gate::slo::{SloPolicy, spawn_slo_ticker};
use chaos_gate::state::{AppState, create_client};

#[test]
fn parses_human_readable_durations() {
    assert_eq!(parse_duration("60s").unwrap(), Duration::from_secs(60));
    assert_eq!(parse_duration("2m").unwrap(), Duration::from_secs(120));
    assert_eq!(parse_duration("500ms").unwrap(), Duration::from_millis(500));
    assert_eq!(parse_duration("1h").unwrap(), Duration::from_secs(3600));
    assert_eq!(parse_duration("15").unwrap(), Duration::from_secs(15));
    assert!(parse_duration("").is_err());
    assert!(parse_duration("abc").is_err());
}

#[tokio::test]
async fn ci_scan_passes_on_healthy_upstream_and_writes_reports() {
    let upstream_app = Router::new().route("/ok", get(|| async { "healthy" }));
    let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_addr: SocketAddr = upstream_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(upstream_listener, upstream_app).await.unwrap();
    });

    let state = AppState::with_config_and_slo(
        format!("http://{upstream_addr}"),
        GatewayConfig::default(),
        SloPolicy {
            max_error_rate: 0.1,
            max_p95_ms: 2000.0,
            min_requests: 3,
            window_secs: 10,
        },
    )
    .await;
    let ticker = spawn_slo_ticker(state.clone());

    let proxy_app = build_router(state.clone());
    let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr: SocketAddr = proxy_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(proxy_listener, proxy_app).await.unwrap();
    });

    let client = create_client();
    for _ in 0..4 {
        let req = Request::builder()
            .method("GET")
            .uri(format!("http://{proxy_addr}/ok"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(client.request(req).await.unwrap().status(), StatusCode::OK);
    }

    let report = run_ci_scan(state, Duration::from_millis(200)).await;
    ticker.abort();

    assert!(report.passed);
    assert!(report.trips.is_empty());
    assert_eq!(report.telemetry.total_requests, 4);

    let tmp_dir = std::env::temp_dir();
    let json_path = tmp_dir.join("chaos-gate-test-pass.json");
    let md_path = tmp_dir.join("chaos-gate-test-pass.md");
    report
        .write_files(Some(&json_path), Some(&md_path))
        .expect("failed to write reports");

    let parsed: CiScanReport =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    assert!(parsed.passed);

    let md = std::fs::read_to_string(&md_path).unwrap();
    assert!(md.contains("PASS"));
    assert!(md.contains("/ok"));

    let _ = std::fs::remove_file(json_path);
    let _ = std::fs::remove_file(md_path);
}

#[tokio::test]
async fn ci_scan_fails_when_slo_trips() {
    let upstream_app = Router::new().route(
        "/broken",
        get(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "boom") }),
    );
    let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_addr: SocketAddr = upstream_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(upstream_listener, upstream_app).await.unwrap();
    });

    let state = AppState::with_config_and_slo(
        format!("http://{upstream_addr}"),
        GatewayConfig {
            flags: vec![FeatureFlag {
                key: "bad-release".to_string(),
                enabled: true,
                rollout_percentage: 100.0,
                target_key: None,
            }],
            chaos_rules: vec![],
        },
        SloPolicy {
            max_error_rate: 0.1,
            max_p95_ms: 2000.0,
            min_requests: 3,
            window_secs: 10,
        },
    )
    .await;
    let ticker = spawn_slo_ticker(state.clone());

    let proxy_app = build_router(state.clone());
    let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr: SocketAddr = proxy_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(proxy_listener, proxy_app).await.unwrap();
    });

    let client = create_client();
    for _ in 0..4 {
        let req = Request::builder()
            .method("GET")
            .uri(format!("http://{proxy_addr}/broken"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            client.request(req).await.unwrap().status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    let report = run_ci_scan(state, Duration::from_millis(650)).await;
    ticker.abort();

    assert!(!report.passed);
    assert!(!report.trips.is_empty());
    assert_eq!(report.trips[0].route, "/broken");
    assert!(report.to_markdown().contains("FAIL"));
}
