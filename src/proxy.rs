use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, Request, Response, StatusCode, Uri};
use rand::Rng;

use crate::config::ChaosRule;
use crate::slo::RequestOutcome;
use crate::state::AppState;

const HOP_BY_HOP_HEADERS: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
];

pub fn strip_hop_by_hop_headers(headers: &mut HeaderMap) {
    let mut extra_headers: Vec<HeaderName> = Vec::new();
    for value in headers.get_all("connection") {
        if let Ok(s) = value.to_str() {
            for part in s.split(',') {
                let trimmed = part.trim();
                if !trimmed.is_empty()
                    && let Ok(name) = HeaderName::from_bytes(trimmed.as_bytes())
                {
                    extra_headers.push(name);
                }
            }
        }
    }

    for name in HOP_BY_HOP_HEADERS {
        headers.remove(*name);
    }
    for name in extra_headers {
        headers.remove(&name);
    }
}

pub fn build_upstream_uri(upstream_base: &str, original_uri: &Uri) -> Result<Uri, StatusCode> {
    let base = upstream_base.trim_end_matches('/');
    let path_and_query = original_uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");

    let target = format!("{base}{path_and_query}");
    target.parse::<Uri>().map_err(|_| StatusCode::BAD_GATEWAY)
}

async fn apply_chaos(rule: &ChaosRule) -> Option<StatusCode> {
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

pub async fn proxy_handler(
    State(state): State<AppState>,
    mut req: Request<Body>,
) -> Result<Response<Body>, StatusCode> {
    // Lock-free snapshot read (nanoseconds, zero mutexes, zero disk I/O).
    let config = state.config.load();

    // Evaluate percentage feature flags deterministically and inject X-Feature-Flags upstream.
    let client_ip = req
        .headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim);
    let active_flags = config.evaluate_active_flags(req.headers(), client_ip);
    if !active_flags.is_empty()
        && let Ok(val) = active_flags.join(",").parse()
    {
        req.headers_mut().insert("x-feature-flags", val);
    }

    let route = req.uri().path().to_string();
    let req_start = Instant::now();

    if let Some(rule) = config.match_chaos_rule(&route)
        && let Some(override_status) = apply_chaos(rule).await
    {
        state.slo.record(
            &route,
            RequestOutcome {
                timestamp: Instant::now(),
                status: override_status.as_u16(),
                duration_ms: req_start.elapsed().as_secs_f64() * 1000.0,
                fault_injected: true,
            },
        );
        return Ok(Response::builder()
            .status(override_status)
            .body(Body::empty())
            .unwrap());
    }

    let target_uri = build_upstream_uri(&state.upstream, req.uri())?;
    *req.uri_mut() = target_uri;

    strip_hop_by_hop_headers(req.headers_mut());
    // Remove Host so hyper sets it from the target URI.
    req.headers_mut().remove(axum::http::header::HOST);

    let start = Instant::now();
    let upstream_resp = match state.client.request(req).await {
        Ok(resp) => resp,
        Err(_) => {
            state.slo.record(
                &route,
                RequestOutcome {
                    timestamp: Instant::now(),
                    status: StatusCode::BAD_GATEWAY.as_u16(),
                    duration_ms: req_start.elapsed().as_secs_f64() * 1000.0,
                    fault_injected: false,
                },
            );
            return Err(StatusCode::BAD_GATEWAY);
        }
    };
    let elapsed = start.elapsed();

    state.slo.record(
        &route,
        RequestOutcome {
            timestamp: Instant::now(),
            status: upstream_resp.status().as_u16(),
            duration_ms: elapsed.as_secs_f64() * 1000.0,
            fault_injected: false,
        },
    );

    let (mut parts, body) = upstream_resp.into_parts();
    strip_hop_by_hop_headers(&mut parts.headers);

    if let Ok(val) = format!("{:.3}", elapsed.as_secs_f64() * 1000.0).parse() {
        parts.headers.insert("x-chaos-upstream-ms", val);
    }

    Ok(Response::from_parts(parts, Body::new(body)))
}
