<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'

interface FeatureFlag {
  key: string
  enabled: boolean
  rollout_percentage: number
  target_key: string | null
}

interface ChaosRule {
  route_prefix: string
  fixed_delay_ms: number
  jitter_range_ms: [number, number]
  http_status_override: number | null
  failure_rate: number
}

interface GatewayConfig {
  flags: FeatureFlag[]
  chaos_rules: ChaosRule[]
}

interface ScanReport {
  id: number
  route: string
  error_rate: number
  p95_ms: number
  reason: string
  created_at: string
}

const config = ref<GatewayConfig>({ flags: [], chaos_rules: [] })
const reports = ref<ScanReport[]>([])
const sseConnected = ref(false)
const saving = ref(false)
const statusMsg = ref('')

// Simulated + live latency samples (ms) for the sparkline
const latencySamples = ref<number[]>([12, 14, 11, 16, 13, 15, 12, 18, 14, 13])

// New flag form
const newFlagKey = ref('')
const newFlagRollout = ref(100)

// New chaos rule form
const newRulePrefix = ref('/api/')
const newRuleDelay = ref(0)
const newRuleJitterMin = ref(0)
const newRuleJitterMax = ref(0)
const newRuleStatus = ref<string>('503')
const newRuleFailureRate = ref(0.5)

let eventSource: EventSource | null = null

const sparklinePoints = computed(() => {
  const samples = latencySamples.value
  if (samples.length === 0) return ''
  const max = Math.max(...samples, 50)
  const w = 320
  const h = 64
  return samples
    .map((v, i) => {
      const x = (i / Math.max(samples.length - 1, 1)) * w
      const y = h - (v / max) * (h - 8) - 4
      return `${x.toFixed(1)},${y.toFixed(1)}`
    })
    .join(' ')
})

const latestP95 = computed(() => {
  if (latencySamples.value.length === 0) return 0
  const sorted = [...latencySamples.value].sort((a, b) => a - b)
  const idx = Math.min(Math.ceil(sorted.length * 0.95) - 1, sorted.length - 1)
  return sorted[idx].toFixed(1)
})

async function fetchInitial() {
  const [cfgRes, repRes] = await Promise.all([
    fetch('/_chaos/api/config'),
    fetch('/_chaos/api/reports'),
  ])
  if (cfgRes.ok) config.value = await cfgRes.json()
  if (repRes.ok) reports.value = await repRes.json()
}

async function saveConfig() {
  saving.value = true
  statusMsg.value = ''
  try {
    const res = await fetch('/_chaos/api/config', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(config.value),
    })
    statusMsg.value = res.ok ? 'SYNCED' : `ERR ${res.status}`
  } finally {
    saving.value = false
  }
}

function toggleFlag(idx: number) {
  config.value.flags[idx].enabled = !config.value.flags[idx].enabled
  saveConfig()
}

function addFlag() {
  const key = newFlagKey.value.trim()
  if (!key) return
  config.value.flags.push({
    key,
    enabled: true,
    rollout_percentage: Number(newFlagRollout.value),
    target_key: null,
  })
  newFlagKey.value = ''
  saveConfig()
}

function removeFlag(idx: number) {
  config.value.flags.splice(idx, 1)
  saveConfig()
}

function addChaosRule() {
  const prefix = newRulePrefix.value.trim()
  if (!prefix) return
  const parsedStatus = newRuleStatus.value.trim() ? Number(newRuleStatus.value) : null
  config.value.chaos_rules.push({
    route_prefix: prefix,
    fixed_delay_ms: Number(newRuleDelay.value),
    jitter_range_ms: [Number(newRuleJitterMin.value), Number(newRuleJitterMax.value)],
    http_status_override: parsedStatus,
    failure_rate: Number(newRuleFailureRate.value),
  })
  saveConfig()
}

function removeChaosRule(idx: number) {
  config.value.chaos_rules.splice(idx, 1)
  saveConfig()
}

function connectSse() {
  eventSource = new EventSource('/_chaos/api/events')
  eventSource.onopen = () => {
    sseConnected.value = true
  }
  eventSource.onerror = () => {
    sseConnected.value = false
  }
  eventSource.onmessage = (ev) => {
    try {
      const parsed = JSON.parse(ev.data)
      if (parsed.type === 'ConfigUpdated') {
        config.value = parsed.payload
      } else if (parsed.type === 'CircuitBreakerTripped') {
        const trip = parsed.payload
        latencySamples.value = [...latencySamples.value.slice(-29), trip.p95_ms]
        reports.value.unshift({
          id: Date.now(),
          route: trip.route,
          error_rate: trip.error_rate,
          p95_ms: trip.p95_ms,
          reason: trip.reason,
          created_at: new Date().toISOString(),
        })
      }
    } catch {
      // ignore keep-alive or malformed frames
    }
  }
}

onMounted(() => {
  fetchInitial()
  connectSse()
})

onUnmounted(() => {
  eventSource?.close()
})
</script>

<template>
  <div class="shell">
    <header class="topbar">
      <div class="brand">
        <span class="dot" :class="{ live: sseConnected }"></span>
        <span>CHAOS-GATE</span>
        <span class="muted">// CONTROL PLANE</span>
      </div>
      <div class="meta">
        <span class="badge" :class="sseConnected ? 'ok' : 'warn'">
          SSE: {{ sseConnected ? 'LIVE' : 'RECONNECTING' }}
        </span>
        <span v-if="statusMsg" class="badge ok">{{ statusMsg }}</span>
      </div>
    </header>

    <main class="grid">
      <section class="card">
        <div class="card-head">
          <h2>LATENCY &amp; SLO TELEMETRY</h2>
          <span class="metric">p95: {{ latestP95 }} ms</span>
        </div>
        <svg viewBox="0 0 320 64" class="sparkline" preserveAspectRatio="none">
          <polyline
            fill="none"
            stroke="#22c55e"
            stroke-width="1.5"
            :points="sparklinePoints"
          />
        </svg>
        <div class="reports" v-if="reports.length">
          <div class="subhead">RECENT CIRCUIT-BREAKER TRIPS</div>
          <div v-for="r in reports.slice(0, 4)" :key="r.id" class="report-row">
            <span class="danger">TRIP</span>
            <span>{{ r.route }}</span>
            <span class="muted">{{ r.reason }}</span>
          </div>
        </div>
      </section>

      <section class="card">
        <div class="card-head">
          <h2>FEATURE FLAGS ({{ config.flags.length }})</h2>
          <button class="btn" @click="saveConfig" :disabled="saving">
            {{ saving ? 'SAVING...' : 'SYNC' }}
          </button>
        </div>

        <div class="list">
          <div v-for="(flag, i) in config.flags" :key="flag.key" class="row">
            <button
              class="toggle"
              :class="{ on: flag.enabled }"
              @click="toggleFlag(i)"
            >
              {{ flag.enabled ? 'ON' : 'OFF' }}
            </button>
            <span class="key">{{ flag.key }}</span>
            <input
              type="number"
              min="0"
              max="100"
              v-model.number="flag.rollout_percentage"
              class="input sm"
              @change="saveConfig"
            />
            <span class="muted">%</span>
            <button class="btn danger-btn" @click="removeFlag(i)">x</button>
          </div>
        </div>

        <form class="add-form" @submit.prevent="addFlag">
          <input v-model="newFlagKey" placeholder="flag-key" class="input" />
          <input
            v-model.number="newFlagRollout"
            type="number"
            min="0"
            max="100"
            class="input sm"
          />
          <button type="submit" class="btn primary">+ FLAG</button>
        </form>
      </section>

      <section class="card full">
        <div class="card-head">
          <h2>CHAOS RULE BUILDER ({{ config.chaos_rules.length }})</h2>
        </div>

        <form class="rule-form" @submit.prevent="addChaosRule">
          <label>
            <span>PREFIX</span>
            <input v-model="newRulePrefix" class="input" placeholder="/api/" />
          </label>
          <label>
            <span>DELAY (MS)</span>
            <input v-model.number="newRuleDelay" type="number" min="0" class="input sm" />
          </label>
          <label>
            <span>JITTER MIN/MAX</span>
            <div class="pair">
              <input v-model.number="newRuleJitterMin" type="number" min="0" class="input sm" />
              <input v-model.number="newRuleJitterMax" type="number" min="0" class="input sm" />
            </div>
          </label>
          <label>
            <span>STATUS</span>
            <input v-model="newRuleStatus" class="input sm" placeholder="503" />
          </label>
          <label>
            <span>FAIL RATE (0-1)</span>
            <input
              v-model.number="newRuleFailureRate"
              type="number"
              step="0.05"
              min="0"
              max="1"
              class="input sm"
            />
          </label>
          <button type="submit" class="btn primary">+ INJECT RULE</button>
        </form>

        <div class="list">
          <div v-for="(rule, i) in config.chaos_rules" :key="i" class="row">
            <span class="key">{{ rule.route_prefix }}</span>
            <span class="muted">
              delay={{ rule.fixed_delay_ms }}ms + [{{ rule.jitter_range_ms[0] }}..{{ rule.jitter_range_ms[1] }}]ms
            </span>
            <span class="warn" v-if="rule.http_status_override">
              HTTP {{ rule.http_status_override }} @ {{ (rule.failure_rate * 100).toFixed(0) }}%
            </span>
            <button class="btn danger-btn" @click="removeChaosRule(i)">REMOVE</button>
          </div>
        </div>
      </section>
    </main>
  </div>
</template>

<style scoped>
.shell {
  max-width: 1120px;
  margin: 0 auto;
  padding: 20px;
}
.topbar {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding-bottom: 16px;
  border-bottom: 1px solid var(--border);
  margin-bottom: 20px;
}
.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  font-weight: 700;
  letter-spacing: 0.06em;
}
.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--warn);
}
.dot.live {
  background: var(--accent);
}
.meta {
  display: flex;
  gap: 8px;
}
.badge {
  padding: 2px 8px;
  border: 1px solid var(--border);
  background: var(--surface);
  font-size: 11px;
}
.badge.ok {
  border-color: var(--accent);
  color: var(--accent);
}
.badge.warn {
  border-color: var(--warn);
  color: var(--warn);
}
.grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
}
.card {
  background: var(--surface);
  border: 1px solid var(--border);
  padding: 16px;
}
.card.full {
  grid-column: 1 / -1;
}
.card-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 12px;
}
h2 {
  margin: 0;
  font-size: 12px;
  letter-spacing: 0.08em;
  color: var(--muted);
}
.metric {
  color: var(--accent);
  font-weight: 600;
}
.sparkline {
  width: 100%;
  height: 64px;
  background: var(--bg);
  border: 1px solid var(--border);
}
.subhead {
  margin-top: 12px;
  margin-bottom: 6px;
  font-size: 11px;
  color: var(--muted);
}
.report-row,
.row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 0;
  border-bottom: 1px solid var(--border);
}
.key {
  flex: 1;
  font-weight: 500;
}
.muted {
  color: var(--muted);
}
.danger {
  color: var(--danger);
  font-weight: 600;
}
.warn {
  color: var(--warn);
}
.input {
  background: var(--bg);
  border: 1px solid var(--border);
  color: var(--text);
  padding: 5px 8px;
}
.input.sm {
  width: 72px;
}
.add-form,
.rule-form {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  align-items: flex-end;
  margin-top: 12px;
}
.rule-form label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 11px;
  color: var(--muted);
}
.pair {
  display: flex;
  gap: 6px;
}
.btn,
.toggle {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  color: var(--text);
  padding: 5px 10px;
  cursor: pointer;
}
.btn.primary {
  border-color: var(--accent);
  color: var(--accent);
}
.btn.danger-btn {
  border-color: var(--danger);
  color: var(--danger);
}
.toggle.on {
  border-color: var(--accent);
  color: var(--accent);
}
</style>
