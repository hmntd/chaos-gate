use axum::Router;
use axum::middleware;
use axum::routing::{any, get, post};
use tower_http::cors::CorsLayer;

use crate::api::{
    demo_start, demo_status, demo_stop, get_config, get_history, get_reports, get_slo,
    require_admin_auth, rollback_history, sse_events, update_config, update_slo,
};
use crate::ofrep::{evaluate_bulk_flags, evaluate_single_flag, ofrep_info};
use crate::proxy::proxy_handler;
use crate::state::AppState;
use crate::ui::serve_ui;

pub fn build_router(state: AppState) -> Router {
    let admin_api = Router::new()
        .route("/_chaos/api/config", get(get_config).put(update_config))
        .route("/_chaos/api/slo", get(get_slo).put(update_slo))
        .route("/_chaos/api/history", get(get_history))
        .route("/_chaos/api/history/{id}/rollback", post(rollback_history))
        .route("/_chaos/api/reports", get(get_reports))
        .route("/_chaos/api/events", get(sse_events))
        .route("/_chaos/api/demo/start", post(demo_start))
        .route("/_chaos/api/demo/stop", post(demo_stop))
        .route("/_chaos/api/demo/status", get(demo_status))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_admin_auth,
        ))
        .layer(CorsLayer::permissive());

    let ofrep_api = Router::new()
        .route("/ofrep/v1/evaluate/flags", post(evaluate_bulk_flags))
        .route("/ofrep/v1/evaluate/flags/{key}", post(evaluate_single_flag))
        .route("/ofrep/{*rest}", any(ofrep_info))
        .route("/ofrep/", any(ofrep_info))
        .layer(CorsLayer::permissive());

    Router::new()
        .merge(admin_api)
        .merge(ofrep_api)
        .route("/_chaos", get(serve_ui))
        .route("/_chaos/", get(serve_ui))
        .route("/_chaos/{*rest}", get(serve_ui))
        .fallback(proxy_handler)
        .with_state(state)
}
