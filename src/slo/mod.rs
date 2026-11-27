pub mod monitor;
pub mod ring_buffer;
pub mod types;

use std::time::Duration;

pub use monitor::SloMonitor;
pub use ring_buffer::RouteRingBuffer;
pub use types::{RequestOutcome, RouteMetrics, SloPolicy, TelemetrySnapshot, TripEvent};

use crate::state::AppState;

const SLO_TICK_INTERVAL: Duration = Duration::from_millis(500);

pub fn spawn_slo_ticker(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(SLO_TICK_INTERVAL);
        loop {
            interval.tick().await;
            state.slo.evaluate_once(&state).await;
        }
    })
}
