use std::net::SocketAddr;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;

use chaos_gate::app::build_router;
use chaos_gate::config::{ChaosRule, FeatureFlag, GatewayConfig};
use chaos_gate::slo::{SloPolicy, spawn_slo_ticker};
use chaos_gate::state::{AppState, create_client};

#[tokio::test]
async fn slo_circuit_breaker_trips_on_upstream_errors_and_broadcasts_event() {
    let upstream_app = Router::new().route(
        "/flaky",
        get(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "upstream error") }),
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
                key: "risky-feature".to_string(),
                enabled: true,
                rollout_percentage: 100.0,
                target_key: None,
            }],
            chaos_rules: vec![ChaosRule {
                route_prefix: "/flaky".to_string(),
                fixed_delay_ms: 0,
                jitter_range_ms: (0, 0),
                http_status_override: None,
                failure_rate: 0.0,
            }],
        },
        SloPolicy {
            max_error_rate: 0.2,
            max_p95_ms: 5000.0,
            min_requests: 5,
            window_secs: 10,
        },
    );

    let mut trip_rx = state.slo.subscribe();
    let ticker = spawn_slo_ticker(state.clone());

    let proxy_app = build_router(state.clone());
    let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr: SocketAddr = proxy_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(proxy_listener, proxy_app).await.unwrap();
    });

    let client = create_client();
    for _ in 0..5 {
        let req = Request::builder()
            .method("GET")
            .uri(format!("http://{proxy_addr}/flaky"))
            .body(Body::empty())
            .unwrap();
        let resp = client.request(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    // Wait for the 500ms background ticker to trip the circuit breaker.
    let event = tokio::time::timeout(std::time::Duration::from_secs(2), trip_rx.recv())
        .await
        .expect("timed out waiting for trip event")
        .expect("trip channel closed");

    assert_eq!(event.route, "/flaky");
    assert!(event.error_rate > 0.2);

    let updated_cfg = state.config.load();
    assert!(!updated_cfg.flags[0].enabled);
    assert!(updated_cfg.chaos_rules.is_empty());

    ticker.abort();
}
