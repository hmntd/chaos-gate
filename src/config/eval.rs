use axum::http::{HeaderMap, HeaderValue, header};
use xxhash_rust::xxh3::Xxh3;

use crate::config::model::{ChaosRule, FeatureFlag, GatewayConfig};

/// Extracts `target_key` from request headers first, falling back to `Cookie` pairs.
pub fn extract_target_value<'a>(headers: &'a HeaderMap, target_key: &str) -> Option<&'a str> {
    if let Some(val) = headers.get(target_key).and_then(|v| v.to_str().ok()) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }

    for cookie_hdr in headers.get_all(header::COOKIE) {
        if let Ok(cookie_str) = cookie_hdr.to_str() {
            for pair in cookie_str.split(';') {
                if let Some((k, v)) = pair.trim().split_once('=')
                    && k.trim().eq_ignore_ascii_case(target_key)
                {
                    let val = v.trim();
                    if !val.is_empty() {
                        return Some(val);
                    }
                }
            }
        }
    }

    None
}

/// Evaluates a feature flag deterministically using streaming XXH3 % 100 with zero heap allocations.
#[inline]
pub fn evaluate_flag_direct(flag: &FeatureFlag, target_value: Option<&str>) -> bool {
    if !flag.enabled {
        return false;
    }
    if flag.rollout_percentage >= 100.0 {
        return true;
    }
    if flag.rollout_percentage <= 0.0 {
        return false;
    }

    let seed = target_value.unwrap_or("default");
    let mut hasher = Xxh3::new();
    hasher.update(flag.key.as_bytes());
    hasher.update(b":");
    hasher.update(seed.as_bytes());
    let bucket = (hasher.digest() % 100) as f64;
    bucket < flag.rollout_percentage
}

impl GatewayConfig {
    /// Looks up `flag_key` and evaluates it deterministically.
    pub fn evaluate_flag(&self, flag_key: &str, target_value: Option<&str>) -> bool {
        let Some(flag) = self.flags.iter().find(|f| f.key == flag_key) else {
            return false;
        };
        evaluate_flag_direct(flag, target_value)
    }

    /// Evaluates all enabled feature flags for the incoming request headers/cookies/IP
    /// and returns the keys of flags that are active.
    pub fn evaluate_active_flags(
        &self,
        headers: &HeaderMap,
        client_ip: Option<&str>,
    ) -> Vec<String> {
        self.flags
            .iter()
            .filter(|flag| {
                let target_key = flag.target_key.as_deref().unwrap_or("x-user-id");
                let target_val = extract_target_value(headers, target_key).or(client_ip);
                evaluate_flag_direct(flag, target_val)
            })
            .map(|flag| flag.key.clone())
            .collect()
    }

    /// Hot-path helper: builds the comma-separated `X-Feature-Flags` header value directly
    /// without allocating an intermediate `Vec<String>`.
    pub fn evaluate_active_flags_header(
        &self,
        headers: &HeaderMap,
        client_ip: Option<&str>,
    ) -> Option<HeaderValue> {
        if self.flags.is_empty() {
            return None;
        }

        let mut joined = String::new();
        for flag in &self.flags {
            let target_key = flag.target_key.as_deref().unwrap_or("x-user-id");
            let target_val = extract_target_value(headers, target_key).or(client_ip);
            if evaluate_flag_direct(flag, target_val) {
                if !joined.is_empty() {
                    joined.push(',');
                }
                joined.push_str(&flag.key);
            }
        }

        if joined.is_empty() {
            None
        } else {
            HeaderValue::from_str(&joined).ok()
        }
    }

    /// Finds the most specific (longest `route_prefix`) chaos rule matching `path`.
    pub fn match_chaos_rule(&self, path: &str) -> Option<&ChaosRule> {
        self.chaos_rules
            .iter()
            .filter(|rule| path.starts_with(&rule.route_prefix))
            .max_by_key(|rule| rule.route_prefix.len())
    }
}

#[cfg(test)]
mod tests {
    use xxhash_rust::xxh3::xxh3_64;

    use super::*;

    #[test]
    fn streaming_xxh3_matches_oneshot_xxh3() {
        let flag = FeatureFlag {
            key: "checkout-v2".to_string(),
            enabled: true,
            rollout_percentage: 50.0,
            target_key: None,
        };
        for seed in ["user-1", "user-42", "default", "alice@example.com"] {
            let oneshot =
                ((xxh3_64(format!("{}:{seed}", flag.key).as_bytes()) % 100) as f64) < 50.0;
            assert_eq!(evaluate_flag_direct(&flag, Some(seed)), oneshot);
        }
    }
}
