use std::net::SocketAddr;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use http_body_util::BodyExt;

use chaos_gate::app::build_router;
use chaos_gate::config::{ChaosRule, FeatureFlag, GatewayConfig};
use chaos_gate::state::{AppState, create_client};

#[test]
fn feature_flag_consistent_hashing_is_deterministic() {
    let config = GatewayConfig {
        flags: vec![
            FeatureFlag {
                key: "new-checkout".to_string(),
                enabled: true,
                rollout_percentage: 50.0,
                target_key: Some("x-user-id".to_string()),
            },
            FeatureFlag {
                key: "disabled-flag".to_string(),
                enabled: false,
                rollout_percentage: 100.0,
                target_key: None,
            },
        ],
        chaos_rules: vec![],
    };

    assert!(!config.evaluate_flag("disabled-flag", Some("user-1")));
    assert!(!config.evaluate_flag("unknown-flag", Some("user-1")));

    // Same user key must always evaluate to the same result.
    let first = config.evaluate_flag("new-checkout", Some("user-42"));
    for _ in 0..10 {
        assert_eq!(config.evaluate_flag("new-checkout", Some("user-42")), first);
    }
}

#[tokio::test]
async fn arc_swap_updates_chaos_rules_atomically() {
    let upstream_app = Router::new().route("/api/orders", get(|| async { "ok" }));
    let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_addr: SocketAddr = upstream_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(upstream_listener, upstream_app).await.unwrap();
    });

    let state = AppState::new(format!("http://{upstream_addr}"));
    let proxy_app = build_router(state.clone());
    let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr: SocketAddr = proxy_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(proxy_listener, proxy_app).await.unwrap();
    });

    let client = create_client();

    let req = Request::builder()
        .method("GET")
        .uri(format!("http://{proxy_addr}/api/orders"))
        .body(Body::empty())
        .unwrap();
    let resp = client.request(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    state.update_config(GatewayConfig {
        flags: vec![],
        chaos_rules: vec![ChaosRule {
            route_prefix: "/api/".to_string(),
            fixed_delay_ms: 0,
            jitter_range_ms: (0, 0),
            http_status_override: Some(503),
            failure_rate: 1.0,
        }],
    });

    let req2 = Request::builder()
        .method("GET")
        .uri(format!("http://{proxy_addr}/api/orders"))
        .body(Body::empty())
        .unwrap();
    let resp2 = client.request(req2).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn injects_x_feature_flags_header_upstream() {
    let upstream_app = Router::new().route(
        "/flags",
        get(|req: Request<Body>| async move {
            req.headers()
                .get("x-feature-flags")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string()
        }),
    );
    let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_addr: SocketAddr = upstream_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(upstream_listener, upstream_app).await.unwrap();
    });

    let state = AppState::with_config(
        format!("http://{upstream_addr}"),
        GatewayConfig {
            flags: vec![
                FeatureFlag {
                    key: "always-on".to_string(),
                    enabled: true,
                    rollout_percentage: 100.0,
                    target_key: None,
                },
                FeatureFlag {
                    key: "always-off".to_string(),
                    enabled: true,
                    rollout_percentage: 0.0,
                    target_key: None,
                },
            ],
            chaos_rules: vec![],
        },
    );
    let proxy_app = build_router(state);
    let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr: SocketAddr = proxy_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(proxy_listener, proxy_app).await.unwrap();
    });

    let client = create_client();
    let req = Request::builder()
        .method("GET")
        .uri(format!("http://{proxy_addr}/flags"))
        .header("x-user-id", "user-123")
        .body(Body::empty())
        .unwrap();

    let resp = client.request(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(String::from_utf8(body.to_vec()).unwrap(), "always-on");
}
