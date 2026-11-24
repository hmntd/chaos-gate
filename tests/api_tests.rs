use std::net::SocketAddr;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;

use chaos_gate::app::build_router;
use chaos_gate::config::{FeatureFlag, GatewayConfig};
use chaos_gate::state::{AppState, create_client};

#[tokio::test]
async fn config_crud_persists_to_sqlite_and_streams_sse() {
    let state = AppState::new("http://127.0.0.1:9999");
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
    let state = AppState::new("http://127.0.0.1:9999");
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
