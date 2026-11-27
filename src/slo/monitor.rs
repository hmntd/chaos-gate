use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use dashmap::DashMap;
use tokio::sync::broadcast;

use crate::api::GatewayEvent;
use crate::slo::ring_buffer::{RouteRingBuffer, SampledOutcome, compute_p95};
use crate::slo::types::{RequestOutcome, RouteMetrics, SloPolicy, TelemetrySnapshot, TripEvent};
use crate::state::AppState;

const DEFAULT_RING_CAPACITY: usize = 1024;
const MAX_TRACKED_ROUTES: usize = 256;
const OVERFLOW_ROUTE_KEY: &str = "__other__";

pub struct SloMonitor {
    routes: DashMap<String, Arc<RouteRingBuffer>>,
    policy: ArcSwap<SloPolicy>,
    last_tripped: DashMap<String, Instant>,
    trip_tx: broadcast::Sender<TripEvent>,
}

impl SloMonitor {
    pub fn new(policy: SloPolicy) -> Self {
        let (trip_tx, _) = broadcast::channel(64);
        Self {
            routes: DashMap::new(),
            policy: ArcSwap::from_pointee(policy),
            last_tripped: DashMap::new(),
            trip_tx,
        }
    }

    pub fn policy(&self) -> SloPolicy {
        (**self.policy.load()).clone()
    }

    pub fn update_policy(&self, policy: SloPolicy) {
        self.policy.store(Arc::new(policy));
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TripEvent> {
        self.trip_tx.subscribe()
    }

    /// Hot-path outcome recording: zero allocations for already-tracked routes.
    pub fn record(&self, route: &str, outcome: RequestOutcome) {
        if let Some(buf) = self.routes.get(route) {
            buf.record(outcome);
            return;
        }

        let key = if self.routes.len() >= MAX_TRACKED_ROUTES {
            OVERFLOW_ROUTE_KEY
        } else {
            route
        };

        if let Some(buf) = self.routes.get(key) {
            buf.record(outcome);
            return;
        }

        let buf = self
            .routes
            .entry(key.to_string())
            .or_insert_with(|| Arc::new(RouteRingBuffer::new(DEFAULT_RING_CAPACITY)))
            .clone();
        buf.record(outcome);
    }

    pub async fn evaluate_once(&self, state: &AppState) -> TelemetrySnapshot {
        let policy = self.policy();
        let window_secs = policy.window_secs.max(1);
        let window = Duration::from_secs(window_secs);
        let now = Instant::now();

        // Snapshot all route ring buffers before any `.await` so DashMap shard locks are never held across awaits.
        let route_snapshots: Vec<(String, Vec<SampledOutcome>)> = self
            .routes
            .iter()
            .map(|entry| (entry.key().clone(), entry.value().snapshot(window)))
            .collect();

        let mut all_durations: Vec<f64> = Vec::new();
        let mut total_requests: usize = 0;
        let mut total_errors: usize = 0;
        let mut route_metrics: Vec<RouteMetrics> = Vec::with_capacity(route_snapshots.len());

        for (route, outcomes) in route_snapshots {
            let total = outcomes.len();
            if total == 0 {
                continue;
            }

            let error_count = outcomes
                .iter()
                .filter(|o| o.status >= 500 && !o.fault_injected)
                .count();
            let fault_injected = outcomes.iter().filter(|o| o.fault_injected).count();
            let error_rate = error_count as f64 / total as f64;

            let mut durations: Vec<f64> = outcomes.iter().map(|o| o.duration_ms).collect();
            let p95_ms = compute_p95(&mut durations);

            all_durations.extend_from_slice(&durations);
            total_requests += total;
            total_errors += error_count;

            route_metrics.push(RouteMetrics {
                route: route.clone(),
                requests: total,
                rps: total as f64 / window_secs as f64,
                error_rate,
                p95_ms,
                fault_injected,
            });

            if total >= policy.min_requests
                && let Some(reason) = breach_reason(&policy, error_rate, p95_ms)
            {
                self.handle_breach(state, &route, error_rate, p95_ms, reason, now, window)
                    .await;
            }
        }

        route_metrics.sort_by(|a, b| a.route.cmp(&b.route));
        let overall_p95 = compute_p95(&mut all_durations);
        let overall_error_rate = if total_requests > 0 {
            total_errors as f64 / total_requests as f64
        } else {
            0.0
        };

        let snapshot = TelemetrySnapshot {
            total_requests,
            rps: total_requests as f64 / window_secs as f64,
            error_rate: overall_error_rate,
            p95_ms: overall_p95,
            routes: route_metrics,
        };

        let _ = state
            .events_tx
            .send(GatewayEvent::TelemetryTick(snapshot.clone()));
        snapshot
    }

    #[allow(clippy::too_many_arguments)]
    async fn handle_breach(
        &self,
        state: &AppState,
        route: &str,
        error_rate: f64,
        p95_ms: f64,
        reason: String,
        now: Instant,
        window: Duration,
    ) {
        let in_cooldown = self
            .last_tripped
            .get(route)
            .is_some_and(|ts| now.duration_since(*ts) < window);
        if in_cooldown {
            return;
        }
        self.last_tripped.insert(route.to_string(), now);

        // Atomically disable active flags and matching chaos rules via RCU (no lost concurrent edits).
        let mut changed = false;
        let updated = state.config.rcu(|current| {
            let mut next = (**current).clone();
            let mut local_changed = false;

            for flag in &mut next.flags {
                if flag.enabled {
                    flag.enabled = false;
                    local_changed = true;
                }
            }
            let before_len = next.chaos_rules.len();
            next.chaos_rules
                .retain(|r| !route.starts_with(&r.route_prefix));
            if next.chaos_rules.len() != before_len {
                local_changed = true;
            }
            changed = local_changed;
            next
        });

        if changed {
            let new_cfg = (**state.config.load()).clone();
            let _ = updated;
            let _ = state.storage.save_config(&new_cfg).await;
            let _ = state.events_tx.send(GatewayEvent::ConfigUpdated(new_cfg));
        }

        let trip_event = TripEvent {
            route: route.to_string(),
            error_rate,
            p95_ms,
            reason,
        };
        let _ = state.storage.save_scan_report(&trip_event).await;
        let _ = state
            .events_tx
            .send(GatewayEvent::CircuitBreakerTripped(trip_event.clone()));
        let _ = self.trip_tx.send(trip_event);
    }
}

fn breach_reason(policy: &SloPolicy, error_rate: f64, p95_ms: f64) -> Option<String> {
    if error_rate > policy.max_error_rate {
        Some(format!(
            "error_rate {:.2} > {:.2}",
            error_rate, policy.max_error_rate
        ))
    } else if p95_ms > policy.max_p95_ms {
        Some(format!("p95_ms {:.1} > {:.1}", p95_ms, policy.max_p95_ms))
    } else {
        None
    }
}
