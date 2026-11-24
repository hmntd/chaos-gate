use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::config::GatewayConfig;
use crate::state::AppState;

const DEFAULT_RING_CAPACITY: usize = 1024;

#[derive(Debug, Clone)]
pub struct RequestOutcome {
    pub timestamp: Instant,
    pub status: u16,
    pub duration_ms: f64,
    pub fault_injected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TripEvent {
    pub route: String,
    pub error_rate: f64,
    pub p95_ms: f64,
    pub reason: String,
}

pub struct RouteRingBuffer {
    head: AtomicUsize,
    slots: Box<[ArcSwap<Option<RequestOutcome>>]>,
}

impl RouteRingBuffer {
    pub fn new(capacity: usize) -> Self {
        let slots = (0..capacity)
            .map(|_| ArcSwap::from_pointee(None))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            head: AtomicUsize::new(0),
            slots,
        }
    }

    pub fn record(&self, outcome: RequestOutcome) {
        let idx = self.head.fetch_add(1, Ordering::Relaxed) % self.slots.len();
        self.slots[idx].store(Arc::new(Some(outcome)));
    }

    pub fn snapshot(&self, window: Duration) -> Vec<RequestOutcome> {
        let now = Instant::now();
        let mut out = Vec::new();
        for slot in &self.slots {
            let guard = slot.load();
            if let Some(ref outcome) = **guard
                && now.duration_since(outcome.timestamp) <= window
            {
                out.push(outcome.clone());
            }
        }
        out
    }
}

pub struct SloMonitor {
    routes: DashMap<String, Arc<RouteRingBuffer>>,
    policy: SloPolicy,
    trip_tx: broadcast::Sender<TripEvent>,
}

impl SloMonitor {
    pub fn new(policy: SloPolicy) -> Self {
        let (trip_tx, _) = broadcast::channel(64);
        Self {
            routes: DashMap::new(),
            policy,
            trip_tx,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TripEvent> {
        self.trip_tx.subscribe()
    }

    pub fn record(&self, route: &str, outcome: RequestOutcome) {
        let buf = self
            .routes
            .entry(route.to_string())
            .or_insert_with(|| Arc::new(RouteRingBuffer::new(DEFAULT_RING_CAPACITY)))
            .clone();
        buf.record(outcome);
    }

    pub fn evaluate_once(&self, state: &AppState) {
        let window = Duration::from_secs(self.policy.window_secs);

        for entry in self.routes.iter() {
            let route = entry.key();
            let outcomes = entry.value().snapshot(window);
            let total = outcomes.len();
            if total < self.policy.min_requests {
                continue;
            }

            let error_count = outcomes
                .iter()
                .filter(|o| o.status >= 500 && !o.fault_injected)
                .count();
            let error_rate = error_count as f64 / total as f64;

            let mut durations: Vec<f64> = outcomes.iter().map(|o| o.duration_ms).collect();
            durations.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let p95_idx = ((durations.len() as f64 * 0.95).ceil() as usize)
                .saturating_sub(1)
                .min(durations.len() - 1);
            let p95_ms = durations[p95_idx];

            let reason = if error_rate > self.policy.max_error_rate {
                Some(format!(
                    "error_rate {:.2} > {:.2}",
                    error_rate, self.policy.max_error_rate
                ))
            } else if p95_ms > self.policy.max_p95_ms {
                Some(format!(
                    "p95_ms {:.1} > {:.1}",
                    p95_ms, self.policy.max_p95_ms
                ))
            } else {
                None
            };

            if let Some(reason) = reason {
                // Atomically flip off matching chaos rules and disable active flags.
                let current = state.config.load();
                let mut next: GatewayConfig = (**current).clone();
                let mut changed = false;

                for flag in &mut next.flags {
                    if flag.enabled {
                        flag.enabled = false;
                        changed = true;
                    }
                }
                let before_len = next.chaos_rules.len();
                next.chaos_rules
                    .retain(|r| !route.starts_with(&r.route_prefix));
                if next.chaos_rules.len() != before_len {
                    changed = true;
                }

                if changed {
                    state.update_config(next);
                }

                let trip_event = TripEvent {
                    route: route.clone(),
                    error_rate,
                    p95_ms,
                    reason,
                };
                let _ = state.storage.save_scan_report(&trip_event);
                let _ = state
                    .events_tx
                    .send(crate::api::GatewayEvent::CircuitBreakerTripped(
                        trip_event.clone(),
                    ));
                let _ = self.trip_tx.send(trip_event);
            }
        }
    }
}

pub fn spawn_slo_ticker(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(500));
        loop {
            interval.tick().await;
            state.slo.evaluate_once(&state);
        }
    })
}
