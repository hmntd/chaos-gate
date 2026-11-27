use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, Response, StatusCode, header};
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use xxhash_rust::xxh3::Xxh3;

use crate::config::{FeatureFlag, evaluate_flag_direct};
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
pub struct OfrepEvalRequest {
    #[serde(default)]
    pub context: HashMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OfrepFlagResponse {
    pub key: String,
    pub value: bool,
    pub variant: String,
    pub reason: String,
    pub metadata: HashMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfrepBulkResponse {
    pub flags: Vec<OfrepFlagResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfrepErrorResponse {
    pub key: String,
    pub error_code: String,
    pub error_details: String,
}

fn value_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn extract_context_target(flag: &FeatureFlag, context: &HashMap<String, Value>) -> Option<String> {
    if let Some(target_key) = flag.target_key.as_deref()
        && let Some(val) = context.get(target_key).and_then(value_to_string)
    {
        return Some(val);
    }
    context.get("targetingKey").and_then(value_to_string)
}

fn evaluate_ofrep_flag(flag: &FeatureFlag, context: &HashMap<String, Value>) -> OfrepFlagResponse {
    let target = extract_context_target(flag, context);
    let value = evaluate_flag_direct(flag, target.as_deref());

    let reason = if !flag.enabled {
        "DISABLED"
    } else if flag.rollout_percentage >= 100.0 || flag.rollout_percentage <= 0.0 {
        "STATIC"
    } else {
        "SPLIT"
    };

    let mut metadata = HashMap::with_capacity(2);
    metadata.insert(
        "rolloutPercentage".to_string(),
        Value::from(flag.rollout_percentage),
    );
    if let Some(ref tk) = flag.target_key {
        metadata.insert("targetKey".to_string(), Value::from(tk.clone()));
    }

    OfrepFlagResponse {
        key: flag.key.clone(),
        value,
        variant: if value { "on" } else { "off" }.to_string(),
        reason: reason.to_string(),
        metadata,
    }
}

/// Computes a deterministic ETag directly from active flags + sorted evaluation context
/// using streaming XXH3 (no JSON serialization, and unaffected by chaos-rule edits).
fn flags_etag(flags: &[FeatureFlag], context: &HashMap<String, Value>) -> String {
    let mut hasher = Xxh3::new();
    for flag in flags {
        hasher.update(flag.key.as_bytes());
        hasher.update(&[u8::from(flag.enabled)]);
        hasher.update(&flag.rollout_percentage.to_bits().to_le_bytes());
        if let Some(ref tk) = flag.target_key {
            hasher.update(tk.as_bytes());
        }
        hasher.update(b"\x1f");
    }

    hasher.update(b"\x1e");
    let mut ctx_keys: Vec<&String> = context.keys().collect();
    ctx_keys.sort();
    for k in ctx_keys {
        hasher.update(k.as_bytes());
        hasher.update(b"=");
        if let Some(v) = context.get(k) {
            hasher.update(v.to_string().as_bytes());
        }
        hasher.update(b"\x1f");
    }

    format!("\"{:016x}\"", hasher.digest())
}

pub async fn evaluate_single_flag(
    State(state): State<AppState>,
    Path(key): Path<String>,
    body: Option<Json<OfrepEvalRequest>>,
) -> Response<axum::body::Body> {
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let config = state.config.load();

    let Some(flag) = config.flags.iter().find(|f| f.key == key) else {
        let err = OfrepErrorResponse {
            key: key.clone(),
            error_code: "FLAG_NOT_FOUND".to_string(),
            error_details: format!("Flag '{key}' not found"),
        };
        return (StatusCode::NOT_FOUND, Json(err)).into_response();
    };

    let result = evaluate_ofrep_flag(flag, &req.context);
    (StatusCode::OK, Json(result)).into_response()
}

pub async fn evaluate_bulk_flags(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Option<Json<OfrepEvalRequest>>,
) -> Response<axum::body::Body> {
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let config = state.config.load();
    let etag = flags_etag(&config.flags, &req.context);

    if let Some(if_none_match) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        && if_none_match.trim() == etag
    {
        let mut resp = StatusCode::NOT_MODIFIED.into_response();
        if let Ok(val) = HeaderValue::from_str(&etag) {
            resp.headers_mut().insert(header::ETAG, val);
        }
        return resp;
    }

    let flags = config
        .flags
        .iter()
        .map(|flag| evaluate_ofrep_flag(flag, &req.context))
        .collect();

    let mut resp = (StatusCode::OK, Json(OfrepBulkResponse { flags })).into_response();
    if let Ok(val) = HeaderValue::from_str(&etag) {
        resp.headers_mut().insert(header::ETAG, val);
    }
    resp
}

pub async fn ofrep_info() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "protocol": "ofrep",
            "version": "v1",
            "endpoints": {
                "single": "POST /ofrep/v1/evaluate/flags/{key}",
                "bulk": "POST /ofrep/v1/evaluate/flags"
            }
        })),
    )
}
