use std::net::SocketAddr;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use http_body_util::BodyExt;

use chaos_gate::app::build_router;
use chaos_gate::state::{AppState, create_client};

async fn start_mock_upstream() -> SocketAddr {
    let app = Router::new()
        .route(
            "/hello",
            get(|req: Request<Body>| async move {
                let has_conn = req.headers().contains_key("connection");
                let has_custom_hop = req.headers().contains_key("x-custom-hop");
                let query = req.uri().query().unwrap_or("");
                format!("hello! query={query} conn={has_conn} hop={has_custom_hop}")
            }),
        )
        .route("/echo", post(|body: axum::body::Bytes| async move { body }));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

async fn start_proxy(upstream_addr: SocketAddr) -> SocketAddr {
    let state = AppState::new(format!("http://{upstream_addr}")).await;
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

#[tokio::test]
async fn forwards_get_strips_hop_by_hop_and_measures_rtt() {
    let upstream = start_mock_upstream().await;
    let proxy = start_proxy(upstream).await;
    let client = create_client();

    let req = Request::builder()
        .method("GET")
        .uri(format!("http://{proxy}/hello?foo=bar"))
        .header("connection", "x-custom-hop")
        .header("x-custom-hop", "secret")
        .header("keep-alive", "timeout=5")
        .body(Body::empty())
        .unwrap();

    let resp = client.request(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers().contains_key("x-chaos-upstream-ms"));

    let body_bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(body_bytes.to_vec()).unwrap();
    assert_eq!(text, "hello! query=foo=bar conn=false hop=false");
}

#[tokio::test]
async fn streams_post_body_through_proxy() {
    let upstream = start_mock_upstream().await;
    let proxy = start_proxy(upstream).await;
    let client = create_client();

    let payload = "streaming-payload-123";
    let req = Request::builder()
        .method("POST")
        .uri(format!("http://{proxy}/echo"))
        .body(Body::from(payload))
        .unwrap();

    let resp = client.request(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body_bytes = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body_bytes, payload.as_bytes());
}

#[tokio::test]
async fn reserved_routes_bypass_fallback() {
    let upstream = start_mock_upstream().await;
    let proxy = start_proxy(upstream).await;
    let client = create_client();

    for path in ["/_chaos/status", "/ofrep/v1/evaluate"] {
        let req = Request::builder()
            .method("GET")
            .uri(format!("http://{proxy}{path}"))
            .body(Body::empty())
            .unwrap();
        let resp = client.request(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(!resp.headers().contains_key("x-chaos-upstream-ms"));
    }
}
