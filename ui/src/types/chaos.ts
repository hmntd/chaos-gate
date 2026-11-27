export interface FeatureFlag {
  key: string
  enabled: boolean
  rollout_percentage: number
  target_key: string | null
}

export interface ChaosRule {
  route_prefix: string
  fixed_delay_ms: number
  jitter_range_ms: [number, number]
  http_status_override: number | null
  failure_rate: number
}

export interface GatewayConfig {
  flags: FeatureFlag[]
  chaos_rules: ChaosRule[]
}

export interface RuleHistoryEntry {
  id: number
  config: GatewayConfig
  created_at: string
}

export interface SloPolicy {
  max_error_rate: number
  max_p95_ms: number
  min_requests: number
  window_secs: number
}

export interface RouteMetrics {
  route: string
  requests: number
  rps: number
  error_rate: number
  p95_ms: number
  fault_injected: number
}

export interface TelemetrySnapshot {
  total_requests: number
  rps: number
  error_rate: number
  p95_ms: number
  routes: RouteMetrics[]
}

export interface ScanReport {
  id: number
  route: string
  error_rate: number
  p95_ms: number
  reason: string
  created_at: string
}
