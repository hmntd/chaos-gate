use std::time::Duration;

use axum::http::StatusCode;
use rand::Rng;

use crate::config::ChaosRule;

/// Applies a matched `ChaosRule`: sleeps asynchronously for latency/jitter injection,
/// and optionally returns an HTTP status code to short-circuit the request.
pub async fn apply_chaos(rule: &ChaosRule) -> Option<StatusCode> {
    let (min_jitter, max_jitter) = rule.jitter_range_ms;
    let jitter_ms = if max_jitter > min_jitter {
        rand::rng().random_range(min_jitter..=max_jitter)
    } else {
        min_jitter
    };

    let total_delay = rule.fixed_delay_ms.saturating_add(jitter_ms);
    if total_delay > 0 {
        tokio::time::sleep(Duration::from_millis(total_delay)).await;
    }

    if let Some(status_code) = rule.http_status_override
        && rule.failure_rate > 0.0
        && (rule.failure_rate >= 1.0 || rand::rng().random::<f64>() < rule.failure_rate)
    {
        return StatusCode::from_u16(status_code).ok();
    }

    None
}
