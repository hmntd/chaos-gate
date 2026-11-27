use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::slo::{SloPolicy, TelemetrySnapshot, TripEvent};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CiScanReport {
    pub duration_secs: f64,
    pub passed: bool,
    pub slo_policy: SloPolicy,
    pub telemetry: TelemetrySnapshot,
    pub trips: Vec<TripEvent>,
}

/// Parses human-readable durations such as `"60s"`, `"2m"`, `"500ms"`, `"1h"`, or plain seconds `"30"`.
pub fn parse_duration(input: &str) -> Result<Duration, String> {
    let s = input.trim().to_ascii_lowercase();
    if s.is_empty() {
        return Err("duration cannot be empty".to_string());
    }

    if let Some(ms) = s.strip_suffix("ms") {
        let val: u64 = ms
            .trim()
            .parse()
            .map_err(|_| format!("invalid millisecond duration: '{input}'"))?;
        return Ok(Duration::from_millis(val));
    }

    if let Some(secs) = s.strip_suffix('s') {
        let val: u64 = secs
            .trim()
            .parse()
            .map_err(|_| format!("invalid second duration: '{input}'"))?;
        return Ok(Duration::from_secs(val));
    }

    if let Some(mins) = s.strip_suffix('m') {
        let val: u64 = mins
            .trim()
            .parse()
            .map_err(|_| format!("invalid minute duration: '{input}'"))?;
        return Ok(Duration::from_secs(val.saturating_mul(60)));
    }

    if let Some(hours) = s.strip_suffix('h') {
        let val: u64 = hours
            .trim()
            .parse()
            .map_err(|_| format!("invalid hour duration: '{input}'"))?;
        return Ok(Duration::from_secs(val.saturating_mul(3600)));
    }

    let secs: u64 = s
        .parse()
        .map_err(|_| format!("invalid duration '{input}': use e.g. 60s, 2m, 500ms"))?;
    Ok(Duration::from_secs(secs))
}

impl CiScanReport {
    pub fn to_markdown(&self) -> String {
        let mut md = String::new();
        let status = if self.passed {
            "PASS (No SLO Violations)"
        } else {
            "FAIL (SLO Circuit Breaker Tripped)"
        };

        let _ = writeln!(md, "# chaos-gate Resilience Report");
        let _ = writeln!(md);
        let _ = writeln!(md, "- **Result**: {status}");
        let _ = writeln!(md, "- **Scan Window**: {:.1}s", self.duration_secs);
        let _ = writeln!(
            md,
            "- **SLO Thresholds**: max error rate `{:.1}%`, max p95 `{:.1} ms`, min requests `{}`",
            self.slo_policy.max_error_rate * 100.0,
            self.slo_policy.max_p95_ms,
            self.slo_policy.min_requests
        );
        let _ = writeln!(
            md,
            "- **Observed Traffic**: `{}` requests (`{:.2}` req/s), error rate `{:.2}%`, p95 `{:.1} ms`",
            self.telemetry.total_requests,
            self.telemetry.rps,
            self.telemetry.error_rate * 100.0,
            self.telemetry.p95_ms
        );
        let _ = writeln!(md);

        if !self.telemetry.routes.is_empty() {
            let _ = writeln!(md, "## Route Breakdown");
            let _ = writeln!(md);
            let _ = writeln!(
                md,
                "| Route | Requests | RPS | p95 (ms) | Error Rate | Faults Injected |"
            );
            let _ = writeln!(md, "| --- | ---: | ---: | ---: | ---: | ---: |");
            for r in &self.telemetry.routes {
                let _ = writeln!(
                    md,
                    "| `{}` | {} | {:.2} | {:.1} | {:.2}% | {} |",
                    r.route,
                    r.requests,
                    r.rps,
                    r.p95_ms,
                    r.error_rate * 100.0,
                    r.fault_injected
                );
            }
            let _ = writeln!(md);
        }

        if !self.trips.is_empty() {
            let _ = writeln!(md, "## Circuit-Breaker Trips ({})", self.trips.len());
            let _ = writeln!(md);
            for t in &self.trips {
                let _ = writeln!(
                    md,
                    "- **`{}`**: {} (error rate `{:.2}%`, p95 `{:.1} ms`)",
                    t.route,
                    t.reason,
                    t.error_rate * 100.0,
                    t.p95_ms
                );
            }
            let _ = writeln!(md);
        }

        md
    }

    pub fn write_files(
        &self,
        json_path: Option<&Path>,
        md_path: Option<&Path>,
    ) -> Result<(), String> {
        if let Some(path) = json_path {
            let json = serde_json::to_string_pretty(self)
                .map_err(|e| format!("failed to serialize json report: {e}"))?;
            std::fs::write(path, json)
                .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        }

        if let Some(path) = md_path {
            std::fs::write(path, self.to_markdown())
                .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        }
        Ok(())
    }
}

/// Runs a headless CI scan window, collecting any SLO trips and producing a final `CiScanReport`.
pub async fn run_ci_scan(state: AppState, duration: Duration) -> CiScanReport {
    let mut trip_rx = state.slo.subscribe();
    let mut trips: Vec<TripEvent> = Vec::new();
    let deadline = tokio::time::sleep(duration);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            _ = &mut deadline => break,
            recv = trip_rx.recv() => {
                match recv {
                    Ok(ev) => trips.push(ev),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }

    // Run one final evaluation pass at window close and drain any newly emitted trip events.
    let telemetry = state.slo.evaluate_once(&state).await;
    while let Ok(ev) = trip_rx.try_recv() {
        trips.push(ev);
    }

    CiScanReport {
        duration_secs: duration.as_secs_f64(),
        passed: trips.is_empty(),
        slo_policy: state.slo.policy(),
        telemetry,
        trips,
    }
}
