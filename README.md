<p align="center">
  <img src="ui/public/favicon.svg" alt="chaos-gate logo" width="64" height="64" />
</p>

<h1 align="center">chaos-gate</h1>

<p align="center">
  Single-binary, edge-cached feature flag evaluation service and automated chaos testing proxy built in Rust with an embedded Vue 3 control plane.
</p>

---

## Overview

`chaos-gate` sits transparently in front of your HTTP microservices to combine progressive delivery, deterministic feature flag evaluation, synthetic fault/latency injection, and an automated Service Level Objective (SLO) circuit breaker in one executable.

It compiles its Vue 3 + TypeScript dashboard directly into the binary via `rust-embed`, stores rule history and incident reports in a local SQLite database (WAL mode via SeaORM), and exposes both an OpenFeature Remote Evaluation Protocol (OFREP v1) API and a real-time Server-Sent Events (SSE) stream.

## What Problem It Resolves

High-velocity engineering teams deploy multiple times a day, yet production incidents commonly stem from two gaps:

1. **All-or-nothing rollouts** -- shipping a feature directly to 100% of users without deterministic percentage bucketing or an automated rollback trigger.
2. **Untested failure modes** -- services that behave reliably under ideal local conditions but fail or cascade when downstream dependencies experience latency spikes, jitter, or `503`/`429` responses.

`chaos-gate` addresses both without requiring intrusive code changes in your backend services:

- **Deterministic progressive rollouts**: Evaluates percentage feature flags on the hot path using streaming `xxhash` (`XXH3 % 100`) against `X-User-ID`, custom headers, cookies, or client IP, injecting active flags upstream via `X-Feature-Flags` and serving standard OFREP v1 queries.
- **Controlled fault and latency injection**: Injects fixed delays, random jitter ranges, and probabilistic HTTP status overrides (`500`, `503`, `429`, etc.) by longest-prefix route matching.
- **Automated SLO safety net**: Records every request outcome into a lock-free, zero-allocation packed `AtomicU64` ring buffer per route and evaluates rolling error rates and $O(n)$ p95 latencies every 500ms. When an upstream breaches your SLO threshold, `chaos-gate` atomically disables active flags and matching chaos rules via `ArcSwap::rcu`, persists a scan report to SQLite, and broadcasts the rollback over SSE.

## Architecture & Engineering Highlights

- **Lock-free hot path**: Reads configuration and upstream targets via `ArcSwap` in nanoseconds with zero mutex locks and zero disk I/O on proxied requests.
- **Zero-allocation telemetry**: Packs status code, fault flag, 0.1ms-precision duration, and timestamp offset into a single `AtomicU64` per ring-buffer slot, with bounded route cardinality.
- **SeaORM + SQLite (WAL mode)**: Zero-setup local persistence (`chaos-gate.db`) for rule history snapshots, one-click rollbacks, and SLO trip reports.
- **OpenFeature (OFREP v1) + `@chaos-gate/sdk`**: Native `POST /ofrep/v1/evaluate/flags` and `POST /ofrep/v1/evaluate/flags/{key}` endpoints with `ETag`/`304 Not Modified` caching and a zero-dependency TypeScript client SDK (`sdk/`).
- **Embedded Control Plane (`/_chaos`)**: Pure-dark-mode Vue 3 + TypeScript dashboard built with Atomic Design, live SSE p95 latency sparkline, per-route metrics, SLO policy editor, feature flag toggles, chaos rule builder, and inspectable rule history rollback.

---

## Quick Start

### Option 1: Docker Compose (Recommended)

Start `chaos-gate` together with a sample upstream (`nginx:alpine`) and persistent SQLite volume:

```bash
docker compose up --build -d
```

Open the control plane at [http://localhost:3000/_chaos](http://localhost:3000/_chaos).

To protect `/_chaos/api/*` with a bearer token:

```bash
CHAOS_GATE_ADMIN_TOKEN=your-secret-token docker compose up --build -d
```

Control built-in demo traffic from the CLI (or click **START DEMO** in the UI):

```bash
docker compose exec chaos-gate chaos-gate demo start
docker compose exec chaos-gate chaos-gate demo stop
```

### Option 2: Run Locally with Built-in Demo Mode

Spins up an embedded mock upstream (`/api/auth`, `/api/checkout`, `/api/search`) and realistic traffic immediately:

```bash
cargo run -- --demo
```

Open [http://127.0.0.1:3000/_chaos](http://127.0.0.1:3000/_chaos) to observe live latency graphs, toggle flags, inject chaos rules, and trigger SLO circuit-breaker rollbacks.

### Option 3: Proxy an Existing Service

```bash
cargo run -- \
  --upstream http://127.0.0.1:8080 \
  --listen 0.0.0.0:3000 \
  --db-path ./chaos-gate.db
```

Send a request through the proxy:

```bash
curl -i -H "X-User-ID: user-42" http://127.0.0.1:3000/
```

Forwarded responses include `x-chaos-upstream-ms` with the measured upstream round-trip time, and upstream services receive evaluated flags in the `X-Feature-Flags` request header.

---

## Declarative Configuration (`chaos.yaml`)

Place a `chaos.yaml` file in your project root (or pass `--config path/to/chaos.yaml`) to initialize flags, chaos rules, and SLO thresholds declaratively. See [chaos.yaml.example](chaos.yaml.example):

```yaml
slo:
  max_error_rate: 0.05
  max_p95_ms: 500
  min_requests: 5
  window_secs: 10

flags:
  - key: new-checkout-v2
    enabled: true
    rollout_percentage: 50
    target_key: x-user-id

chaos_rules:
  - route_prefix: /api/checkout
    fixed_delay_ms: 150
    jitter_range_ms: [10, 50]
    http_status_override: 503
    failure_rate: 0.1
```

---

## OpenFeature (OFREP v1) & Client SDK

Query feature flags from any OpenFeature-compatible client or directly over HTTP:

```bash
# Bulk evaluation (supports ETag / If-None-Match -> 304 Not Modified)
curl -i -X POST http://localhost:3000/ofrep/v1/evaluate/flags \
  -H "Content-Type: application/json" \
  -d '{"context":{"targetingKey":"user-42"}}'

# Single-flag evaluation
curl -i -X POST http://localhost:3000/ofrep/v1/evaluate/flags/new-checkout-v2 \
  -H "Content-Type: application/json" \
  -d '{"context":{"targetingKey":"user-42"}}'
```

Using the lightweight TypeScript SDK in [sdk/](sdk/README.md):

```ts
import { ChaosGateClient } from './sdk/src/index'

const flags = new ChaosGateClient({
  baseUrl: 'http://localhost:3000',
  context: { targetingKey: 'user-42' },
})

await flags.init()

if (flags.getBoolean('new-checkout-v2', false)) {
  // serve feature
}

flags.onCircuitBreakerTrip((trip) => {
  console.warn(`SLO tripped on ${trip.route}: ${trip.reason}`)
})
```

---

## Headless CI Resilience Scanner (`--ci-scan`)

Run `chaos-gate` for a fixed window during staging or GitHub Actions E2E suites. It writes JSON (`chaos-report.json`) and Markdown (`chaos-report.md`) resilience reports and exits with code `1` if any SLO threshold is breached:

```bash
chaos-gate \
  --upstream http://127.0.0.1:8080 \
  --config chaos.yaml \
  --ci-scan 60s \
  --report-json chaos-report.json \
  --report-md chaos-report.md
```

---

## CLI Reference

| Flag / Subcommand | Env Variable | Default | Description |
| --- | --- | --- | --- |
| `--upstream <URL>` | -- | `http://127.0.0.1:8080` | Target upstream service base URL |
| `--listen <ADDR>` | -- | `0.0.0.0:3000` | Socket address to bind |
| `--config <PATH>` | -- | `./chaos.yaml` (if present) | Declarative YAML config path |
| `--db-path <PATH>` | `CHAOS_GATE_DB_PATH` | `chaos-gate.db` | SQLite database file path |
| `--admin-token <TOKEN>` | `CHAOS_GATE_ADMIN_TOKEN` | unset (disabled) | Bearer token protecting `/_chaos/api/*` |
| `--demo` | -- | `false` | Launch embedded mock upstream and demo traffic |
| `--ci-scan <DURATION>` | -- | unset | Run headless scan (e.g. `60s`, `2m`, `500ms`) and exit `1` on SLO breach |
| `--report-json <PATH>` | -- | `chaos-report.json` | JSON report output path for `--ci-scan` |
| `--report-md <PATH>` | -- | `chaos-report.md` | Markdown report output path for `--ci-scan` |
| `demo start [--url] [--token]` | `CHAOS_GATE_ADMIN_TOKEN` | `http://127.0.0.1:3000` | Start demo traffic on a running instance |
| `demo stop [--url] [--token]` | `CHAOS_GATE_ADMIN_TOKEN` | `http://127.0.0.1:3000` | Stop demo traffic and restore original upstream |

---

## Internal Control Plane API

All `/_chaos/api/*` endpoints accept `Authorization: Bearer <token>`, `X-Chaos-Token: <token>`, or `?token=<token>` (for SSE) when `--admin-token` is enabled.

- `GET /_chaos/api/config` / `PUT /_chaos/api/config` -- Read or atomically update flags and chaos rules.
- `GET /_chaos/api/slo` / `PUT /_chaos/api/slo` -- Read or update SLO circuit-breaker policy.
- `GET /_chaos/api/history` -- List saved configuration snapshots.
- `POST /_chaos/api/history/{id}/rollback` -- Atomically roll back to a previous snapshot.
- `GET /_chaos/api/reports` -- List recorded circuit-breaker trip reports.
- `GET /_chaos/api/events` -- Live SSE stream (`TelemetryTick`, `ConfigUpdated`, `CircuitBreakerTripped`, `SloPolicyUpdated`, `DemoStatusChanged`).
- `POST /_chaos/api/demo/start` / `POST /_chaos/api/demo/stop` / `GET /_chaos/api/demo/status` -- Control live demo mode.

---

## Development & Verification

```bash
# Build Vue 3 + TypeScript UI (embedded into Rust binary via rust-embed)
cd ui && npm ci && npm run build && cd ..

# Type-check the TypeScript SDK
./ui/node_modules/.bin/tsc -p sdk/tsconfig.json --noEmit

# Format, lint, and run all Rust unit + integration tests
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

GitHub Actions workflows:
- [`.github/workflows/ci.yml`](.github/workflows/ci.yml) -- builds the UI, type-checks the SDK, and runs `cargo fmt`, `cargo clippy`, and `cargo test`.
- [`.github/workflows/release.yml`](.github/workflows/release.yml) -- builds and publishes Linux (`x86_64`, `aarch64`), macOS (`aarch64`, `x86_64`), and Windows (`x86_64`) release archives with SHA-256 checksums on every `v*` tag.
