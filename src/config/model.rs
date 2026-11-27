use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::slo::SloPolicy;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FeatureFlag {
    pub key: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Rollout percentage in `0.0..=100.0`.
    #[serde(default = "default_rollout")]
    pub rollout_percentage: f64,
    /// Optional header or cookie key used for consistent hashing.
    #[serde(default)]
    pub target_key: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_rollout() -> f64 {
    100.0
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChaosRule {
    pub route_prefix: String,
    #[serde(default)]
    pub fixed_delay_ms: u64,
    /// Inclusive jitter range `(min_ms, max_ms)` added to `fixed_delay_ms`.
    #[serde(default)]
    pub jitter_range_ms: (u64, u64),
    #[serde(default)]
    pub http_status_override: Option<u16>,
    /// Probability in `0.0..=1.0` of triggering `http_status_override`.
    #[serde(default)]
    pub failure_rate: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct GatewayConfig {
    #[serde(default)]
    pub flags: Vec<FeatureFlag>,
    #[serde(default)]
    pub chaos_rules: Vec<ChaosRule>,
}

impl GatewayConfig {
    pub fn validate(&self) -> Result<(), &'static str> {
        for flag in &self.flags {
            if flag.key.trim().is_empty() {
                return Err("feature flag key cannot be empty");
            }
            if !flag.rollout_percentage.is_finite()
                || !(0.0..=100.0).contains(&flag.rollout_percentage)
            {
                return Err("rollout_percentage must be between 0.0 and 100.0");
            }
        }
        for rule in &self.chaos_rules {
            if rule.route_prefix.trim().is_empty() {
                return Err("chaos rule route_prefix cannot be empty");
            }
            if !rule.failure_rate.is_finite() || !(0.0..=1.0).contains(&rule.failure_rate) {
                return Err("failure_rate must be between 0.0 and 1.0");
            }
        }
        Ok(())
    }

    pub fn demo_default() -> Self {
        Self {
            flags: vec![FeatureFlag {
                key: "new-checkout-v2".to_string(),
                enabled: true,
                rollout_percentage: 50.0,
                target_key: None,
            }],
            chaos_rules: vec![ChaosRule {
                route_prefix: "/api/checkout".to_string(),
                fixed_delay_ms: 150,
                jitter_range_ms: (10, 50),
                http_status_override: None,
                failure_rate: 0.0,
            }],
        }
    }
}

/// Declarative `chaos.yaml` schema loaded from the user's project root.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ChaosFileConfig {
    #[serde(default)]
    pub flags: Vec<FeatureFlag>,
    #[serde(default)]
    pub chaos_rules: Vec<ChaosRule>,
    #[serde(default)]
    pub slo: Option<SloPolicy>,
}

impl ChaosFileConfig {
    pub fn from_yaml_str(content: &str) -> Result<Self, String> {
        serde_yml::from_str(content).map_err(|e| format!("invalid chaos.yaml: {e}"))
    }

    pub fn from_yaml_file(path: &Path) -> Result<Self, String> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        Self::from_yaml_str(&content)
    }

    pub fn into_parts(self) -> (GatewayConfig, Option<SloPolicy>) {
        (
            GatewayConfig {
                flags: self.flags,
                chaos_rules: self.chaos_rules,
            },
            self.slo,
        )
    }
}
