use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use rand::Rng;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::api::{DemoStatus, GatewayEvent};
use crate::state::{AppState, create_client};

struct DemoSession {
    traffic_handle: JoinHandle<()>,
    upstream_handle: Option<JoinHandle<()>>,
    previous_upstream: Option<String>,
}

#[derive(Clone, Default)]
pub struct DemoController {
    session: Arc<Mutex<Option<DemoSession>>>,
}

impl DemoController {
    pub async fn start(
        &self,
        state: &AppState,
        proxy_addr: SocketAddr,
        use_embedded_upstream: bool,
    ) -> bool {
        let mut guard = self.session.lock().await;
        if let Some(s) = guard.as_ref()
            && !s.traffic_handle.is_finished()
        {
            return true;
        }

        let (upstream_handle, previous_upstream) = if use_embedded_upstream {
            let prev = state.current_upstream();
            let (demo_addr, handle) = start_demo_upstream().await;
            state.set_upstream(format!("http://{demo_addr}"));
            (Some(handle), Some(prev))
        } else {
            (None, None)
        };

        let target_addr = normalize_loopback(proxy_addr);
        let traffic_handle = spawn_demo_traffic(target_addr);

        *guard = Some(DemoSession {
            traffic_handle,
            upstream_handle,
            previous_upstream,
        });
        drop(guard);

        let _ = state
            .events_tx
            .send(GatewayEvent::DemoStatusChanged(DemoStatus {
                running: true,
            }));
        true
    }

    pub async fn stop(&self, state: &AppState) -> bool {
        let mut guard = self.session.lock().await;
        if let Some(session) = guard.take() {
            session.traffic_handle.abort();
            if let Some(h) = session.upstream_handle {
                h.abort();
            }
            if let Some(prev) = session.previous_upstream {
                state.set_upstream(prev);
            }
        }
        drop(guard);

        let _ = state
            .events_tx
            .send(GatewayEvent::DemoStatusChanged(DemoStatus {
                running: false,
            }));
        false
    }

    pub async fn is_running(&self) -> bool {
        let guard = self.session.lock().await;
        guard
            .as_ref()
            .is_some_and(|s| !s.traffic_handle.is_finished())
    }
}

pub fn normalize_loopback(addr: SocketAddr) -> SocketAddr {
    if addr.ip().is_unspecified() {
        let ip = match addr.ip() {
            IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        };
        SocketAddr::new(ip, addr.port())
    } else {
        addr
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

pub async fn start_demo_upstream() -> (SocketAddr, JoinHandle<()>) {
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
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (addr, handle)
}

pub fn spawn_demo_traffic(proxy_addr: SocketAddr) -> JoinHandle<()> {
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
