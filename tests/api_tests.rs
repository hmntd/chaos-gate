use std::net::SocketAddr;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;

use chaos_gate::app::build_router;
use chaos_gate::config::{FeatureFlag, GatewayConfig};
use chaos_gate::slo::SloPolicy;
use chaos_gate::state::{AppState, create_client};
use chaos_gate::storage::RuleHistoryEntry;

#[tokio::test]
async fn config_crud_persists_to_sqlite_and_streams_sse() {
    let state = AppState::new("http://127.0.0.1:9999").await;
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = create_client();

    // Connect to SSE stream before updating config.
    let sse_req = Request::builder()
        .method("GET")
        .uri(format!("http://{addr}/_chaos/api/events"))
        .body(Body::empty())
        .unwrap();
    let mut sse_resp = client.request(sse_req).await.unwrap();
    assert_eq!(sse_resp.status(), StatusCode::OK);

    // PUT new config.
    let new_cfg = GatewayConfig {
        flags: vec![FeatureFlag {
            key: "sse-flag".to_string(),
            enabled: true,
            rollout_percentage: 100.0,
            target_key: None,
        }],
        chaos_rules: vec![],
    };
    let put_req = Request::builder()
        .method("PUT")
        .uri(format!("http://{addr}/_chaos/api/config"))
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&new_cfg).unwrap()))
        .unwrap();
    let put_resp = client.request(put_req).await.unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK);

    // Verify GET /_chaos/api/config returns the updated config.
    let get_req = Request::builder()
        .method("GET")
        .uri(format!("http://{addr}/_chaos/api/config"))
        .body(Body::empty())
        .unwrap();
    let get_resp = client.request(get_req).await.unwrap();
    assert_eq!(get_resp.status(), StatusCode::OK);
    let body = get_resp.into_body().collect().await.unwrap().to_bytes();
    let fetched: GatewayConfig = serde_json::from_slice(&body).unwrap();
    assert_eq!(fetched, new_cfg);

    // Verify GET /_chaos/api/history recorded it.
    let hist_req = Request::builder()
        .method("GET")
        .uri(format!("http://{addr}/_chaos/api/history"))
        .body(Body::empty())
        .unwrap();
    let hist_resp = client.request(hist_req).await.unwrap();
    assert_eq!(hist_resp.status(), StatusCode::OK);
    let hist_body = hist_resp.into_body().collect().await.unwrap().to_bytes();
    let hist_text = String::from_utf8(hist_body.to_vec()).unwrap();
    assert!(hist_text.contains("sse-flag"));

    // Verify SSE stream received the ConfigUpdated event.
    let frame = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        sse_resp.body_mut().frame(),
    )
    .await
    .expect("timed out waiting for SSE frame")
    .expect("stream ended")
    .expect("frame error");
    let data = frame.into_data().expect("expected data frame");
    let text = String::from_utf8(data.to_vec()).unwrap();
    assert!(text.contains("ConfigUpdated"));
    assert!(text.contains("sse-flag"));
}

#[tokio::test]
async fn demo_start_status_stop_endpoints_work() {
    let state = AppState::new("http://127.0.0.1:9999").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let _ = state.listen_addr.set(addr);

    let app = build_router(state);
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = create_client();

    // Start demo traffic.
    let start_req = Request::builder()
        .method("POST")
        .uri(format!("http://{addr}/_chaos/api/demo/start"))
        .body(Body::empty())
        .unwrap();
    let start_resp = client.request(start_req).await.unwrap();
    assert_eq!(start_resp.status(), StatusCode::OK);
    let body = start_resp.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8(body.to_vec()).unwrap().contains("true"));

    // Check status.
    let status_req = Request::builder()
        .method("GET")
        .uri(format!("http://{addr}/_chaos/api/demo/status"))
        .body(Body::empty())
        .unwrap();
    let status_resp = client.request(status_req).await.unwrap();
    assert_eq!(status_resp.status(), StatusCode::OK);
    let body = status_resp.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8(body.to_vec()).unwrap().contains("true"));

    // Stop demo traffic.
    let stop_req = Request::builder()
        .method("POST")
        .uri(format!("http://{addr}/_chaos/api/demo/stop"))
        .body(Body::empty())
        .unwrap();
    let stop_resp = client.request(stop_req).await.unwrap();
    assert_eq!(stop_resp.status(), StatusCode::OK);
    let body = stop_resp.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8(body.to_vec()).unwrap().contains("false"));
}

#[tokio::test]
async fn slo_policy_get_and_put_updates_monitor() {
    let state = AppState::new("http://127.0.0.1:9999").await;
    let app = build_router(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = create_client();
    let new_policy = SloPolicy {
        max_error_rate: 0.1,
        max_p95_ms: 250.0,
        min_requests: 3,
        window_secs: 15,
    };

    let put_req = Request::builder()
        .method("PUT")
        .uri(format!("http://{addr}/_chaos/api/slo"))
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&new_policy).unwrap()))
        .unwrap();
    let put_resp = client.request(put_req).await.unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK);

    let get_req = Request::builder()
        .method("GET")
        .uri(format!("http://{addr}/_chaos/api/slo"))
        .body(Body::empty())
        .unwrap();
    let get_resp = client.request(get_req).await.unwrap();
    assert_eq!(get_resp.status(), StatusCode::OK);
    let body = get_resp.into_body().collect().await.unwrap().to_bytes();
    let fetched: SloPolicy = serde_json::from_slice(&body).unwrap();
    assert_eq!(fetched, new_policy);
}

#[tokio::test]
async fn history_rollback_restores_previous_config_and_handles_missing_id() {
    let state = AppState::new("http://127.0.0.1:9999").await;
    let app = build_router(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = create_client();

    let cfg_v1 = GatewayConfig {
        flags: vec![FeatureFlag {
            key: "v1-flag".to_string(),
            enabled: true,
            rollout_percentage: 25.0,
            target_key: None,
        }],
        chaos_rules: vec![],
    };
    let cfg_v2 = GatewayConfig {
        flags: vec![FeatureFlag {
            key: "v2-flag".to_string(),
            enabled: true,
            rollout_percentage: 100.0,
            target_key: None,
        }],
        chaos_rules: vec![],
    };

    for cfg in [&cfg_v1, &cfg_v2] {
        let req = Request::builder()
            .method("PUT")
            .uri(format!("http://{addr}/_chaos/api/config"))
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(cfg).unwrap()))
            .unwrap();
        assert_eq!(client.request(req).await.unwrap().status(), StatusCode::OK);
    }

    let hist_req = Request::builder()
        .method("GET")
        .uri(format!("http://{addr}/_chaos/api/history"))
        .body(Body::empty())
        .unwrap();
    let hist_body = client
        .request(hist_req)
        .await
        .unwrap()
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes();
    let entries: Vec<RuleHistoryEntry> = serde_json::from_slice(&hist_body).unwrap();
    let v1_entry = entries
        .iter()
        .find(|e| e.config == cfg_v1)
        .expect("v1 entry missing");

    // Roll back to v1.
    let rb_req = Request::builder()
        .method("POST")
        .uri(format!(
            "http://{addr}/_chaos/api/history/{}/rollback",
            v1_entry.id
        ))
        .body(Body::empty())
        .unwrap();
    let rb_resp = client.request(rb_req).await.unwrap();
    assert_eq!(rb_resp.status(), StatusCode::OK);
    let rb_body = rb_resp.into_body().collect().await.unwrap().to_bytes();
    let restored: GatewayConfig = serde_json::from_slice(&rb_body).unwrap();
    assert_eq!(restored, cfg_v1);
    assert_eq!(*state.config.load().as_ref(), cfg_v1);

    // Non-existent ID returns 404.
    let missing_req = Request::builder()
        .method("POST")
        .uri(format!("http://{addr}/_chaos/api/history/99999/rollback"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        client.request(missing_req).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn admin_token_protects_chaos_api_while_leaving_ofrep_open() {
    let state = AppState::new("http://127.0.0.1:9999")
        .await
        .with_admin_token(Some("super-secret".to_string()));
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = create_client();

    // Unauthenticated /_chaos/api/config -> 401.
    let req_unauth = Request::builder()
        .method("GET")
        .uri(format!("http://{addr}/_chaos/api/config"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        client.request(req_unauth).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    // Wrong token -> 401.
    let req_wrong = Request::builder()
        .method("GET")
        .uri(format!("http://{addr}/_chaos/api/config"))
        .header(header::AUTHORIZATION, "Bearer wrong")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        client.request(req_wrong).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    // Correct Bearer token -> 200.
    let req_ok = Request::builder()
        .method("GET")
        .uri(format!("http://{addr}/_chaos/api/config"))
        .header(header::AUTHORIZATION, "Bearer super-secret")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        client.request(req_ok).await.unwrap().status(),
        StatusCode::OK
    );

    // Query param token for SSE -> 200.
    let req_sse = Request::builder()
        .method("GET")
        .uri(format!(
            "http://{addr}/_chaos/api/events?token=super-secret"
        ))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        client.request(req_sse).await.unwrap().status(),
        StatusCode::OK
    );

    // OFREP evaluation endpoint stays accessible without admin token.
    let req_ofrep = Request::builder()
        .method("POST")
        .uri(format!("http://{addr}/ofrep/v1/evaluate/flags"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        client.request(req_ofrep).await.unwrap().status(),
        StatusCode::OK
    );
}
