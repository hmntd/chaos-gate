use std::net::SocketAddr;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use http_body_util::BodyExt;

use chaos_gate::app::build_router;
use chaos_gate::config::{FeatureFlag, GatewayConfig};
use chaos_gate::ofrep::{OfrepBulkResponse, OfrepErrorResponse, OfrepFlagResponse};
use chaos_gate::state::{AppState, create_client};

async fn spawn_server(state: AppState) -> SocketAddr {
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

#[tokio::test]
async fn ofrep_single_flag_evaluation_handles_enabled_disabled_and_not_found() {
    let state = AppState::with_config(
        "http://127.0.0.1:9999",
        GatewayConfig {
            flags: vec![
                FeatureFlag {
                    key: "checkout-v2".to_string(),
                    enabled: true,
                    rollout_percentage: 50.0,
                    target_key: Some("user_id".to_string()),
                },
                FeatureFlag {
                    key: "killed-flag".to_string(),
                    enabled: false,
                    rollout_percentage: 100.0,
                    target_key: None,
                },
            ],
            chaos_rules: vec![],
        },
    )
    .await;
    let addr = spawn_server(state).await;
    let client = create_client();

    // 1. Evaluate split flag with custom context attribute.
    let req = Request::builder()
        .method("POST")
        .uri(format!("http://{addr}/ofrep/v1/evaluate/flags/checkout-v2"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"context":{"user_id":"user-42"}}"#))
        .unwrap();
    let resp = client.request(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let eval: OfrepFlagResponse = serde_json::from_slice(&body).unwrap();
    assert_eq!(eval.key, "checkout-v2");
    assert_eq!(eval.reason, "SPLIT");
    assert_eq!(eval.variant, if eval.value { "on" } else { "off" });

    // 2. Disabled flag returns DISABLED + false.
    let req2 = Request::builder()
        .method("POST")
        .uri(format!("http://{addr}/ofrep/v1/evaluate/flags/killed-flag"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"context":{"targetingKey":"user-42"}}"#))
        .unwrap();
    let resp2 = client.request(req2).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::OK);
    let body2 = resp2.into_body().collect().await.unwrap().to_bytes();
    let eval2: OfrepFlagResponse = serde_json::from_slice(&body2).unwrap();
    assert!(!eval2.value);
    assert_eq!(eval2.reason, "DISABLED");
    assert_eq!(eval2.variant, "off");

    // 3. Unknown flag returns 404 with OFREP FLAG_NOT_FOUND error payload.
    let req3 = Request::builder()
        .method("POST")
        .uri(format!(
            "http://{addr}/ofrep/v1/evaluate/flags/does-not-exist"
        ))
        .body(Body::empty())
        .unwrap();
    let resp3 = client.request(req3).await.unwrap();
    assert_eq!(resp3.status(), StatusCode::NOT_FOUND);
    let body3 = resp3.into_body().collect().await.unwrap().to_bytes();
    let err: OfrepErrorResponse = serde_json::from_slice(&body3).unwrap();
    assert_eq!(err.error_code, "FLAG_NOT_FOUND");
}

#[tokio::test]
async fn ofrep_bulk_evaluation_supports_etag_and_invalidates_on_config_swap() {
    let state = AppState::with_config(
        "http://127.0.0.1:9999",
        GatewayConfig {
            flags: vec![FeatureFlag {
                key: "beta-ui".to_string(),
                enabled: true,
                rollout_percentage: 100.0,
                target_key: None,
            }],
            chaos_rules: vec![],
        },
    )
    .await;
    let addr = spawn_server(state.clone()).await;
    let client = create_client();

    // 1. Initial bulk fetch returns 200 OK with ETag.
    let req1 = Request::builder()
        .method("POST")
        .uri(format!("http://{addr}/ofrep/v1/evaluate/flags"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"context":{"targetingKey":"u1"}}"#))
        .unwrap();
    let resp1 = client.request(req1).await.unwrap();
    assert_eq!(resp1.status(), StatusCode::OK);
    let etag = resp1
        .headers()
        .get(header::ETAG)
        .expect("missing ETag header")
        .to_str()
        .unwrap()
        .to_string();
    let body1 = resp1.into_body().collect().await.unwrap().to_bytes();
    let bulk: OfrepBulkResponse = serde_json::from_slice(&body1).unwrap();
    assert_eq!(bulk.flags.len(), 1);
    assert!(bulk.flags[0].value);
    assert_eq!(bulk.flags[0].reason, "STATIC");

    // 2. Conditional request with matching If-None-Match returns 304 Not Modified.
    let req2 = Request::builder()
        .method("POST")
        .uri(format!("http://{addr}/ofrep/v1/evaluate/flags"))
        .header("content-type", "application/json")
        .header(header::IF_NONE_MATCH, &etag)
        .body(Body::from(r#"{"context":{"targetingKey":"u1"}}"#))
        .unwrap();
    let resp2 = client.request(req2).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::NOT_MODIFIED);

    // 3. After atomic config swap, the same ETag returns 200 OK with updated value.
    state.update_config(GatewayConfig {
        flags: vec![FeatureFlag {
            key: "beta-ui".to_string(),
            enabled: false,
            rollout_percentage: 100.0,
            target_key: None,
        }],
        chaos_rules: vec![],
    });
    let req3 = Request::builder()
        .method("POST")
        .uri(format!("http://{addr}/ofrep/v1/evaluate/flags"))
        .header("content-type", "application/json")
        .header(header::IF_NONE_MATCH, &etag)
        .body(Body::from(r#"{"context":{"targetingKey":"u1"}}"#))
        .unwrap();
    let resp3 = client.request(req3).await.unwrap();
    assert_eq!(resp3.status(), StatusCode::OK);
    let body3 = resp3.into_body().collect().await.unwrap().to_bytes();
    let bulk3: OfrepBulkResponse = serde_json::from_slice(&body3).unwrap();
    assert!(!bulk3.flags[0].value);
    assert_eq!(bulk3.flags[0].reason, "DISABLED");
}

#[tokio::test]
async fn ofrep_evaluation_matches_proxy_x_feature_flags_header() {
    let upstream_app = Router::new().route(
        "/check",
        get(|req: Request<Body>| async move {
            req.headers()
                .get("x-feature-flags")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string()
        }),
    );
    let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_addr = upstream_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(upstream_listener, upstream_app).await.unwrap();
    });

    let state = AppState::with_config(
        format!("http://{upstream_addr}"),
        GatewayConfig {
            flags: vec![FeatureFlag {
                key: "consistent-rollout".to_string(),
                enabled: true,
                rollout_percentage: 50.0,
                target_key: None,
            }],
            chaos_rules: vec![],
        },
    )
    .await;
    let proxy_addr = spawn_server(state).await;
    let client = create_client();

    for user in ["user-1", "user-2", "user-3", "user-42", "user-99"] {
        let ofrep_req = Request::builder()
            .method("POST")
            .uri(format!(
                "http://{proxy_addr}/ofrep/v1/evaluate/flags/consistent-rollout"
            ))
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"context":{{"targetingKey":"{user}"}}}}"#
            )))
            .unwrap();
        let ofrep_resp = client.request(ofrep_req).await.unwrap();
        let ofrep_body = ofrep_resp.into_body().collect().await.unwrap().to_bytes();
        let eval: OfrepFlagResponse = serde_json::from_slice(&ofrep_body).unwrap();

        let proxy_req = Request::builder()
            .method("GET")
            .uri(format!("http://{proxy_addr}/check"))
            .header("x-user-id", user)
            .body(Body::empty())
            .unwrap();
        let proxy_resp = client.request(proxy_req).await.unwrap();
        let proxy_body = proxy_resp.into_body().collect().await.unwrap().to_bytes();
        let header_flags = String::from_utf8(proxy_body.to_vec()).unwrap();
        let proxy_enabled = header_flags.contains("consistent-rollout");

        assert_eq!(eval.value, proxy_enabled, "mismatch for {user}");
    }
}
