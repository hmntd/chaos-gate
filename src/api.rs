use std::convert::Infallible;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::config::GatewayConfig;
use crate::slo::TripEvent;
use crate::state::AppState;
use crate::storage::{RuleHistoryEntry, ScanReport};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum GatewayEvent {
    ConfigUpdated(GatewayConfig),
    CircuitBreakerTripped(TripEvent),
}

pub async fn get_config(State(state): State<AppState>) -> Json<GatewayConfig> {
    let cfg = state.config.load();
    Json((**cfg).clone())
}

pub async fn update_config(
    State(state): State<AppState>,
    Json(new_config): Json<GatewayConfig>,
) -> StatusCode {
    state.update_config(new_config.clone());
    let _ = state.storage.save_config(&new_config);
    let _ = state
        .events_tx
        .send(GatewayEvent::ConfigUpdated(new_config));
    StatusCode::OK
}

pub async fn get_history(State(state): State<AppState>) -> Json<Vec<RuleHistoryEntry>> {
    Json(state.storage.list_history(50))
}

pub async fn get_reports(State(state): State<AppState>) -> Json<Vec<ScanReport>> {
    Json(state.storage.list_scan_reports(50))
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DemoStatus {
    pub running: bool,
}

pub async fn demo_start(State(state): State<AppState>) -> Result<Json<DemoStatus>, StatusCode> {
    let addr = *state
        .listen_addr
        .get()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let running = state.demo.start(addr).await;
    Ok(Json(DemoStatus { running }))
}

pub async fn demo_stop(State(state): State<AppState>) -> Json<DemoStatus> {
    let running = state.demo.stop().await;
    Json(DemoStatus { running })
}

pub async fn demo_status(State(state): State<AppState>) -> Json<DemoStatus> {
    let running = state.demo.is_running().await;
    Json(DemoStatus { running })
}

pub async fn sse_events(
    State(state): State<AppState>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
    let rx = state.events_tx.subscribe();
    let event_stream = futures_util::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let data = serde_json::to_string(&ev).unwrap_or_default();
                    return Some((Ok(Event::default().data(data)), rx));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });

    Sse::new(event_stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    )
}
