import { onMounted, onUnmounted, ref } from 'vue'
import type {
  ChaosRule,
  FeatureFlag,
  GatewayConfig,
  RuleHistoryEntry,
  ScanReport,
  SloPolicy,
  TelemetrySnapshot,
} from '../types/chaos'

const TOKEN_STORAGE_KEY = 'chaos_gate_admin_token'

export function useChaosGate() {
  const config = ref<GatewayConfig>({ flags: [], chaos_rules: [] })
  const history = ref<RuleHistoryEntry[]>([])
  const slo = ref<SloPolicy>({
    max_error_rate: 0.5,
    max_p95_ms: 2000,
    min_requests: 5,
    window_secs: 10,
  })
  const telemetry = ref<TelemetrySnapshot>({
    total_requests: 0,
    rps: 0,
    error_rate: 0,
    p95_ms: 0,
    routes: [],
  })
  const reports = ref<ScanReport[]>([])
  const latencySamples = ref<number[]>([])

  const sseConnected = ref(false)
  const demoRunning = ref(false)
  const demoBusy = ref(false)
  const saving = ref(false)
  const savingSlo = ref(false)
  const rollingBackId = ref<number | null>(null)
  const statusMsg = ref('')

  const adminToken = ref<string>(sessionStorage.getItem(TOKEN_STORAGE_KEY) || '')
  const authRequired = ref(false)

  let eventSource: EventSource | null = null

  async function apiFetch(url: string, init: RequestInit = {}): Promise<Response> {
    const headers = new Headers(init.headers)
    if (adminToken.value) {
      headers.set('Authorization', `Bearer ${adminToken.value}`)
    }
    const res = await fetch(url, { ...init, headers })
    if (res.status === 401) {
      authRequired.value = true
    }
    return res
  }

  async function fetchHistory() {
    const res = await apiFetch('/_chaos/api/history')
    if (res.ok) history.value = await res.json()
  }

  async function fetchInitial() {
    const [cfgRes, repRes, sloRes, demoRes, histRes] = await Promise.all([
      apiFetch('/_chaos/api/config'),
      apiFetch('/_chaos/api/reports'),
      apiFetch('/_chaos/api/slo'),
      apiFetch('/_chaos/api/demo/status'),
      apiFetch('/_chaos/api/history'),
    ])
    if (cfgRes.status === 401) return
    authRequired.value = false
    if (cfgRes.ok) config.value = await cfgRes.json()
    if (repRes.ok) reports.value = await repRes.json()
    if (sloRes.ok) slo.value = await sloRes.json()
    if (histRes.ok) history.value = await histRes.json()
    if (demoRes.ok) {
      const data = await demoRes.json()
      demoRunning.value = Boolean(data.running)
    }
  }

  async function unlockWithToken(rawToken: string) {
    adminToken.value = rawToken.trim()
    if (adminToken.value) {
      sessionStorage.setItem(TOKEN_STORAGE_KEY, adminToken.value)
    } else {
      sessionStorage.removeItem(TOKEN_STORAGE_KEY)
    }
    await fetchInitial()
    if (!authRequired.value) {
      reconnectSse()
      statusMsg.value = 'AUTHENTICATED'
    } else {
      statusMsg.value = 'INVALID TOKEN'
    }
  }

  async function saveConfig() {
    saving.value = true
    statusMsg.value = ''
    try {
      const res = await apiFetch('/_chaos/api/config', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(config.value),
      })
      statusMsg.value = res.ok ? 'CONFIG SYNCED' : `ERR ${res.status}`
      if (res.ok) await fetchHistory()
    } finally {
      saving.value = false
    }
  }

  async function rollbackTo(id: number) {
    rollingBackId.value = id
    statusMsg.value = ''
    try {
      const res = await apiFetch(`/_chaos/api/history/${id}/rollback`, {
        method: 'POST',
      })
      if (res.ok) {
        config.value = await res.json()
        statusMsg.value = `ROLLED BACK TO #${id}`
        await fetchHistory()
      } else {
        statusMsg.value = `ROLLBACK ERR ${res.status}`
      }
    } finally {
      rollingBackId.value = null
    }
  }

  async function saveSlo(nextPolicy: SloPolicy) {
    savingSlo.value = true
    statusMsg.value = ''
    try {
      const payload: SloPolicy = {
        max_error_rate: Number(nextPolicy.max_error_rate),
        max_p95_ms: Number(nextPolicy.max_p95_ms),
        min_requests: Math.max(1, Number(nextPolicy.min_requests)),
        window_secs: Math.max(1, Number(nextPolicy.window_secs)),
      }
      slo.value = payload
      const res = await apiFetch('/_chaos/api/slo', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload),
      })
      statusMsg.value = res.ok ? 'SLO UPDATED' : `ERR ${res.status}`
    } finally {
      savingSlo.value = false
    }
  }

  async function toggleDemo() {
    demoBusy.value = true
    statusMsg.value = ''
    try {
      const action = demoRunning.value ? 'stop' : 'start'
      const res = await apiFetch(`/_chaos/api/demo/${action}`, { method: 'POST' })
      if (res.ok) {
        const data = await res.json()
        demoRunning.value = Boolean(data.running)
        statusMsg.value = demoRunning.value ? 'DEMO STARTED' : 'DEMO STOPPED'
      } else {
        statusMsg.value = `DEMO ERR ${res.status}`
      }
    } finally {
      demoBusy.value = false
    }
  }

  function toggleFlag(idx: number) {
    const flag = config.value.flags[idx]
    if (!flag) return
    flag.enabled = !flag.enabled
    void saveConfig()
  }

  function updateFlagRollout(idx: number, rollout: number) {
    const flag = config.value.flags[idx]
    if (!flag) return
    flag.rollout_percentage = rollout
    void saveConfig()
  }

  function addFlag(flag: FeatureFlag) {
    config.value.flags.push(flag)
    void saveConfig()
  }

  function removeFlag(idx: number) {
    config.value.flags.splice(idx, 1)
    void saveConfig()
  }

  function addChaosRule(rule: ChaosRule) {
    config.value.chaos_rules.push(rule)
    void saveConfig()
  }

  function removeChaosRule(idx: number) {
    config.value.chaos_rules.splice(idx, 1)
    void saveConfig()
  }

  function connectSse() {
    const sseUrl = adminToken.value
      ? `/_chaos/api/events?token=${encodeURIComponent(adminToken.value)}`
      : '/_chaos/api/events'
    eventSource = new EventSource(sseUrl)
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
          void fetchHistory()
        } else if (parsed.type === 'SloPolicyUpdated') {
          slo.value = parsed.payload
        } else if (parsed.type === 'DemoStatusChanged') {
          demoRunning.value = Boolean(parsed.payload.running)
        } else if (parsed.type === 'TelemetryTick') {
          const snap: TelemetrySnapshot = parsed.payload
          telemetry.value = snap
          latencySamples.value = [...latencySamples.value.slice(-59), snap.p95_ms]
        } else if (parsed.type === 'CircuitBreakerTripped') {
          const trip = parsed.payload
          reports.value.unshift({
            id: Date.now(),
            route: trip.route,
            error_rate: trip.error_rate,
            p95_ms: trip.p95_ms,
            reason: trip.reason,
            created_at: new Date().toISOString(),
          })
          statusMsg.value = `CIRCUIT TRIPPED: ${trip.route}`
        }
      } catch {
        // ignore keep-alive or malformed frames
      }
    }
  }

  function reconnectSse() {
    eventSource?.close()
    eventSource = null
    connectSse()
  }

  onMounted(async () => {
    await fetchInitial()
    if (!authRequired.value) {
      connectSse()
    }
  })

  onUnmounted(() => {
    eventSource?.close()
  })

  return {
    config,
    history,
    slo,
    telemetry,
    reports,
    latencySamples,
    sseConnected,
    demoRunning,
    demoBusy,
    saving,
    savingSlo,
    rollingBackId,
    statusMsg,
    adminToken,
    authRequired,
    fetchHistory,
    unlockWithToken,
    saveConfig,
    rollbackTo,
    saveSlo,
    toggleDemo,
    toggleFlag,
    updateFlagRollout,
    addFlag,
    removeFlag,
    addChaosRule,
    removeChaosRule,
  }
}
