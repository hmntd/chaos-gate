use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use rand::Rng;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::state::create_client;

#[derive(Clone, Default)]
pub struct DemoController {
    handle: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl DemoController {
    pub async fn start(&self, proxy_addr: SocketAddr) -> bool {
        let mut guard = self.handle.lock().await;
        if let Some(h) = guard.as_ref()
            && !h.is_finished()
        {
            return true;
        }
        *guard = Some(spawn_demo_traffic(proxy_addr));
        true
    }

    pub async fn stop(&self) -> bool {
        let mut guard = self.handle.lock().await;
        if let Some(h) = guard.take() {
            h.abort();
        }
        false
    }

    pub async fn is_running(&self) -> bool {
        let guard = self.handle.lock().await;
        guard.as_ref().is_some_and(|h| !h.is_finished())
    }
}

async fn demo_handler(route: &'static str, min_ms: u64, max_ms: u64) -> (StatusCode, String) {
    let delay = rand::rng().random_range(min_ms..=max_ms);
    tokio::time::sleep(Duration::from_millis(delay)).await;
    (
        StatusCode::OK,
        format!(r#"{{"service":"{route}","latency_ms":{delay}}}"#),
    )
}

pub async fn start_demo_upstream() -> SocketAddr {
    let app = Router::new()
        .route("/api/auth", get(|| demo_handler("/api/auth", 8, 25)))
        .route(
            "/api/checkout",
            get(|| demo_handler("/api/checkout", 20, 60)),
        )
        .route("/api/search", get(|| demo_handler("/api/search", 12, 40)));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("failed to bind demo upstream");
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

pub fn spawn_demo_traffic(proxy_addr: SocketAddr) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let client = create_client();
        let routes = ["/api/auth", "/api/checkout", "/api/search"];
        let mut tick: usize = 0;

        loop {
            let route = routes[tick % routes.len()];
            let user_id = format!("demo-user-{}", tick % 20);
            tick = tick.wrapping_add(1);

            if let Ok(req) = Request::builder()
                .method("GET")
                .uri(format!("http://{proxy_addr}{route}"))
                .header("x-user-id", user_id)
                .body(Body::empty())
            {
                let _ = client.request(req).await;
            }

            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    })
}
