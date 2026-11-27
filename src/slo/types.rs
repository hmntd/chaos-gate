use std::time::Instant;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy)]
pub struct RequestOutcome {
    pub timestamp: Instant,
    pub status: u16,
    pub duration_ms: f64,
    pub fault_injected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SloPolicy {
    pub max_error_rate: f64,
    pub max_p95_ms: f64,
    pub min_requests: usize,
    pub window_secs: u64,
}

impl Default for SloPolicy {
    fn default() -> Self {
        Self {
            max_error_rate: 0.5,
            max_p95_ms: 2000.0,
            min_requests: 5,
            window_secs: 10,
        }
    }
}

impl SloPolicy {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.max_error_rate.is_finite() || !(0.0..=1.0).contains(&self.max_error_rate) {
            return Err("max_error_rate must be between 0.0 and 1.0");
        }
        if !self.max_p95_ms.is_finite() || self.max_p95_ms <= 0.0 {
            return Err("max_p95_ms must be > 0");
        }
        if self.min_requests == 0 {
            return Err("min_requests must be >= 1");
        }
        if self.window_secs == 0 {
            return Err("window_secs must be >= 1");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TripEvent {
    pub route: String,
    pub error_rate: f64,
    pub p95_ms: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteMetrics {
    pub route: String,
    pub requests: usize,
    pub rps: f64,
    pub error_rate: f64,
    pub p95_ms: f64,
    pub fault_injected: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub total_requests: usize,
    pub rps: f64,
    pub error_rate: f64,
    pub p95_ms: f64,
    pub routes: Vec<RouteMetrics>,
}
