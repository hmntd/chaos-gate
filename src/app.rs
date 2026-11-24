use axum::Router;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{any, get, post};

use crate::api::{
    demo_start, demo_status, demo_stop, get_config, get_history, get_reports, sse_events,
    update_config,
};
use crate::proxy::proxy_handler;
use crate::state::AppState;
use crate::ui::serve_ui;

async fn ofrep_stub() -> impl IntoResponse {
    (StatusCode::OK, "ofrep evaluation endpoint")
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/_chaos/api/config", get(get_config).put(update_config))
        .route("/_chaos/api/history", get(get_history))
        .route("/_chaos/api/reports", get(get_reports))
        .route("/_chaos/api/events", get(sse_events))
        .route("/_chaos/api/demo/start", post(demo_start))
        .route("/_chaos/api/demo/stop", post(demo_stop))
        .route("/_chaos/api/demo/status", get(demo_status))
        .route("/_chaos", get(serve_ui))
        .route("/_chaos/", get(serve_ui))
        .route("/_chaos/{*rest}", get(serve_ui))
        .route("/ofrep/{*rest}", any(ofrep_stub))
        .route("/ofrep/", any(ofrep_stub))
        .fallback(proxy_handler)
        .with_state(state)
}
