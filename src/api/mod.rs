pub mod auth;
pub mod handlers;
pub mod sse;

use serde::{Deserialize, Serialize};

use crate::config::GatewayConfig;
use crate::slo::{SloPolicy, TelemetrySnapshot, TripEvent};

pub use auth::require_admin_auth;
pub use handlers::{
    demo_start, demo_status, demo_stop, get_config, get_history, get_reports, get_slo,
    rollback_history, update_config, update_slo,
};
pub use sse::sse_events;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DemoStatus {
    pub running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum GatewayEvent {
    ConfigUpdated(GatewayConfig),
    CircuitBreakerTripped(TripEvent),
    TelemetryTick(TelemetrySnapshot),
    DemoStatusChanged(DemoStatus),
    SloPolicyUpdated(SloPolicy),
}
