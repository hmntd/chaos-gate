use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use xxhash_rust::xxh3::xxh3_64;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FeatureFlag {
    pub key: String,
    pub enabled: bool,
    pub rollout_percentage: f64,
    pub target_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChaosRule {
    pub route_prefix: String,
    pub fixed_delay_ms: u64,
    pub jitter_range_ms: (u64, u64),
    pub http_status_override: Option<u16>,
    pub failure_rate: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct GatewayConfig {
    pub flags: Vec<FeatureFlag>,
    pub chaos_rules: Vec<ChaosRule>,
}

impl GatewayConfig {
    pub fn evaluate_flag(&self, flag_key: &str, target_value: Option<&str>) -> bool {
        let Some(flag) = self.flags.iter().find(|f| f.key == flag_key) else {
            return false;
        };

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
        let hash_input = format!("{}:{}", flag.key, seed);
        let hash = xxh3_64(hash_input.as_bytes());
        let bucket = (hash % 100) as f64;
        bucket < flag.rollout_percentage
    }

    pub fn evaluate_active_flags(
        &self,
        headers: &HeaderMap,
        client_ip: Option<&str>,
    ) -> Vec<String> {
        self.flags
            .iter()
            .filter(|flag| {
                let target_header = flag.target_key.as_deref().unwrap_or("x-user-id");
                let target_val = headers
                    .get(target_header)
                    .and_then(|v| v.to_str().ok())
                    .or(client_ip);
                self.evaluate_flag(&flag.key, target_val)
            })
            .map(|flag| flag.key.clone())
            .collect()
    }

    pub fn match_chaos_rule(&self, path: &str) -> Option<&ChaosRule> {
        self.chaos_rules
            .iter()
            .find(|rule| path.starts_with(&rule.route_prefix))
    }
}
