use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use crate::api::{DemoStatus, GatewayEvent};
use crate::config::GatewayConfig;
use crate::slo::SloPolicy;
use crate::state::AppState;
use crate::storage::{RuleHistoryEntry, ScanReport};

const DEFAULT_LIST_LIMIT: u64 = 50;

pub async fn get_config(State(state): State<AppState>) -> Json<GatewayConfig> {
    let cfg = state.config.load();
    Json((**cfg).clone())
}

pub async fn update_config(
    State(state): State<AppState>,
    Json(new_config): Json<GatewayConfig>,
) -> Response {
    if let Err(msg) = new_config.validate() {
        return (StatusCode::BAD_REQUEST, msg).into_response();
    }

    state.update_config(new_config.clone());
    let _ = state.storage.save_config(&new_config).await;
    let _ = state
        .events_tx
        .send(GatewayEvent::ConfigUpdated(new_config));
    StatusCode::OK.into_response()
}

pub async fn get_slo(State(state): State<AppState>) -> Json<SloPolicy> {
    Json(state.slo.policy())
}

pub async fn update_slo(
    State(state): State<AppState>,
    Json(new_policy): Json<SloPolicy>,
) -> Response {
    if let Err(msg) = new_policy.validate() {
        return (StatusCode::BAD_REQUEST, msg).into_response();
    }

    state.slo.update_policy(new_policy.clone());
    let _ = state
        .events_tx
        .send(GatewayEvent::SloPolicyUpdated(new_policy));
    StatusCode::OK.into_response()
}

pub async fn get_history(State(state): State<AppState>) -> Json<Vec<RuleHistoryEntry>> {
    Json(state.storage.list_history(DEFAULT_LIST_LIMIT).await)
}

pub async fn rollback_history(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<GatewayConfig>, StatusCode> {
    let entry = state
        .storage
        .get_history_entry(id)
        .await
        .ok_or(StatusCode::NOT_FOUND)?;

    state.update_config(entry.config.clone());
    let _ = state.storage.save_config(&entry.config).await;
    let _ = state
        .events_tx
        .send(GatewayEvent::ConfigUpdated(entry.config.clone()));

    Ok(Json(entry.config))
}

pub async fn get_reports(State(state): State<AppState>) -> Json<Vec<ScanReport>> {
    Json(state.storage.list_scan_reports(DEFAULT_LIST_LIMIT).await)
}

pub async fn demo_start(State(state): State<AppState>) -> Result<Json<DemoStatus>, StatusCode> {
    let addr = *state
        .listen_addr
        .get()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let running = state.demo.start(&state, addr, true).await;
    Ok(Json(DemoStatus { running }))
}

pub async fn demo_stop(State(state): State<AppState>) -> Json<DemoStatus> {
    let running = state.demo.stop(&state).await;
    Json(DemoStatus { running })
}

pub async fn demo_status(State(state): State<AppState>) -> Json<DemoStatus> {
    let running = state.demo.is_running().await;
    Json(DemoStatus { running })
}
