mod chaos;
pub mod headers;

use std::time::Instant;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderName, HeaderValue, Request, Response, StatusCode, header};

use crate::proxy::chaos::apply_chaos;
use crate::proxy::headers::extract_client_ip;
use crate::slo::RequestOutcome;
use crate::state::AppState;

pub use headers::{build_upstream_uri, strip_hop_by_hop_headers};

const X_FEATURE_FLAGS: HeaderName = HeaderName::from_static("x-feature-flags");
const X_CHAOS_UPSTREAM_MS: HeaderName = HeaderName::from_static("x-chaos-upstream-ms");

pub async fn proxy_handler(
    State(state): State<AppState>,
    mut req: Request<Body>,
) -> Result<Response<Body>, StatusCode> {
    // Lock-free snapshot reads (nanoseconds, zero mutexes, zero disk I/O).
    let config = state.config.load();
    let upstream_base = state.upstream.load();

    // Evaluate percentage feature flags deterministically and inject X-Feature-Flags upstream.
    let client_ip = extract_client_ip(req.headers());
    if let Some(flag_header) = config.evaluate_active_flags_header(req.headers(), client_ip) {
        req.headers_mut().insert(X_FEATURE_FLAGS, flag_header);
    }

    let route = req.uri().path().to_string();
    let req_start = Instant::now();

    if let Some(rule) = config.match_chaos_rule(&route)
        && let Some(override_status) = apply_chaos(rule).await
    {
        record_outcome(&state, &route, override_status, req_start, true);
        return Ok(Response::builder()
            .status(override_status)
            .body(Body::empty())
            .expect("empty synthetic response must build"));
    }

    let target_uri = build_upstream_uri(&upstream_base, req.uri())?;
    *req.uri_mut() = target_uri;

    strip_hop_by_hop_headers(req.headers_mut());
    // Remove Host so hyper sets it from the target URI.
    req.headers_mut().remove(header::HOST);

    let upstream_start = Instant::now();
    let upstream_resp = match state.client.request(req).await {
        Ok(resp) => resp,
        Err(_) => {
            record_outcome(&state, &route, StatusCode::BAD_GATEWAY, req_start, false);
            return Err(StatusCode::BAD_GATEWAY);
        }
    };
    let upstream_elapsed = upstream_start.elapsed();

    // Record total end-to-end duration (including any chaos latency injection) for SLO p95.
    record_outcome(&state, &route, upstream_resp.status(), req_start, false);

    let (mut parts, body) = upstream_resp.into_parts();
    strip_hop_by_hop_headers(&mut parts.headers);

    if let Ok(val) =
        HeaderValue::from_str(&format!("{:.3}", upstream_elapsed.as_secs_f64() * 1000.0))
    {
        parts.headers.insert(X_CHAOS_UPSTREAM_MS, val);
    }

    Ok(Response::from_parts(parts, Body::new(body)))
}

#[inline]
fn record_outcome(
    state: &AppState,
    route: &str,
    status: StatusCode,
    req_start: Instant,
    fault_injected: bool,
) {
    state.slo.record(
        route,
        RequestOutcome {
            timestamp: Instant::now(),
            status: status.as_u16(),
            duration_ms: req_start.elapsed().as_secs_f64() * 1000.0,
            fault_injected,
        },
    );
}
