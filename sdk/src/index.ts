export type EvaluationContext = {
  targetingKey?: string
  [key: string]: string | number | boolean | undefined
}

export interface FlagEvaluation {
  key: string
  value: boolean
  variant: string
  reason: 'STATIC' | 'SPLIT' | 'DISABLED' | 'DEFAULT' | string
  metadata: Record<string, unknown>
}

export interface BulkEvaluationResponse {
  flags: FlagEvaluation[]
}

export interface TripEvent {
  route: string
  error_rate: number
  p95_ms: number
  reason: string
}

export interface ChaosGateClientOptions {
  /** Base URL of your chaos-gate proxy (e.g. "http://localhost:3000"). */
  baseUrl: string
  /** Default evaluation context sent to OFREP endpoints. */
  context?: EvaluationContext
  /** Automatically subscribe to /_chaos/api/events SSE stream on init() (default: true). */
  autoSubscribe?: boolean
  /** Optional admin token for SSE subscription when CHAOS_GATE_ADMIN_TOKEN is enabled. */
  adminToken?: string
  /** Custom fetch implementation (defaults to globalThis.fetch). */
  fetchFn?: typeof fetch
  /** Custom EventSource constructor (defaults to globalThis.EventSource). */
  eventSourceCtor?: typeof EventSource
}

export type FlagsChangedListener = (flags: Record<string, FlagEvaluation>) => void
export type TripListener = (event: TripEvent) => void

/**
 * Lightweight zero-dependency client SDK for chaos-gate.
 *
 * - Evaluates flags via OpenFeature Remote Evaluation Protocol (OFREP v1).
 * - Maintains an in-memory cache with ETag/If-None-Match validation for sub-millisecond reads.
 * - Subscribes to /_chaos/api/events SSE so circuit-breaker rollbacks propagate instantaneously.
 */
export class ChaosGateClient {
  private readonly baseUrl: string
  private readonly adminToken?: string
  private readonly fetchFn: typeof fetch
  private readonly eventSourceCtor?: typeof EventSource
  private readonly autoSubscribe: boolean
  private context: EvaluationContext
  private cache: Map<string, FlagEvaluation> = new Map()
  private etag: string | null = null
  private eventSource: EventSource | null = null
  private changeListeners: Set<FlagsChangedListener> = new Set()
  private tripListeners: Set<TripListener> = new Set()

  constructor(options: ChaosGateClientOptions) {
    this.baseUrl = options.baseUrl.replace(/\/+$/, '')
    this.adminToken = options.adminToken
    this.context = { ...(options.context ?? {}) }
    this.autoSubscribe = options.autoSubscribe ?? true
    this.fetchFn = options.fetchFn ?? globalThis.fetch.bind(globalThis)
    this.eventSourceCtor =
      options.eventSourceCtor ??
      (typeof globalThis.EventSource !== 'undefined' ? globalThis.EventSource : undefined)
  }

  /** Performs initial bulk OFREP sync and optionally opens the live SSE stream. */
  async init(): Promise<Record<string, FlagEvaluation>> {
    const flags = await this.refreshAll()
    if (this.autoSubscribe) {
      this.subscribe()
    }
    return flags
  }

  /** Updates the default evaluation context and refreshes all cached flags. */
  async setContext(context: EvaluationContext): Promise<Record<string, FlagEvaluation>> {
    this.context = { ...context }
    this.etag = null
    return this.refreshAll()
  }

  /** Synchronous, sub-millisecond read from the in-memory flag cache. */
  getBoolean(key: string, defaultValue = false): boolean {
    const entry = this.cache.get(key)
    return entry ? entry.value : defaultValue
  }

  /** Returns a shallow snapshot of all cached flag evaluations. */
  getAll(): Record<string, FlagEvaluation> {
    return Object.fromEntries(this.cache.entries())
  }

  /** Evaluates a single flag via POST /ofrep/v1/evaluate/flags/{key}. */
  async evaluateFlag(
    key: string,
    defaultValue = false,
    contextOverride?: EvaluationContext,
  ): Promise<FlagEvaluation> {
    const mergedContext = { ...this.context, ...(contextOverride ?? {}) }
    const res = await this.fetchFn(
      `${this.baseUrl}/ofrep/v1/evaluate/flags/${encodeURIComponent(key)}`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ context: mergedContext }),
      },
    )

    if (res.status === 404) {
      return {
        key,
        value: defaultValue,
        variant: defaultValue ? 'on' : 'off',
        reason: 'DEFAULT',
        metadata: { errorCode: 'FLAG_NOT_FOUND' },
      }
    }

    if (!res.ok) {
      throw new Error(`OFREP evaluation failed (${res.status}) for flag "${key}"`)
    }

    const evaluation = (await res.json()) as FlagEvaluation
    if (!contextOverride) {
      this.cache.set(evaluation.key, evaluation)
    }
    return evaluation
  }

  /** Bulk-evaluates all flags via POST /ofrep/v1/evaluate/flags with ETag caching. */
  async refreshAll(
    contextOverride?: EvaluationContext,
  ): Promise<Record<string, FlagEvaluation>> {
    const mergedContext = { ...this.context, ...(contextOverride ?? {}) }
    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
    }
    if (!contextOverride && this.etag) {
      headers['If-None-Match'] = this.etag
    }

    const res = await this.fetchFn(`${this.baseUrl}/ofrep/v1/evaluate/flags`, {
      method: 'POST',
      headers,
      body: JSON.stringify({ context: mergedContext }),
    })

    if (res.status === 304) {
      return this.getAll()
    }

    if (!res.ok) {
      throw new Error(`OFREP bulk evaluation failed (${res.status})`)
    }

    const nextEtag = res.headers.get('etag')
    const data = (await res.json()) as BulkEvaluationResponse

    const nextMap = new Map<string, FlagEvaluation>()
    for (const flag of data.flags) {
      nextMap.set(flag.key, flag)
    }

    if (!contextOverride) {
      this.cache = nextMap
      this.etag = nextEtag
      const snapshot = this.getAll()
      for (const listener of this.changeListeners) {
        listener(snapshot)
      }
      return snapshot
    }

    return Object.fromEntries(nextMap.entries())
  }

  /** Opens an SSE subscription to /_chaos/api/events for instant config & rollback updates. */
  subscribe(): void {
    if (this.eventSource || !this.eventSourceCtor) return

    const sseUrl = this.adminToken
      ? `${this.baseUrl}/_chaos/api/events?token=${encodeURIComponent(this.adminToken)}`
      : `${this.baseUrl}/_chaos/api/events`
    const es = new this.eventSourceCtor(sseUrl)
    es.onmessage = (ev: MessageEvent) => {
      try {
        const parsed = JSON.parse(String(ev.data)) as {
          type?: string
          payload?: unknown
        }
        if (parsed.type === 'ConfigUpdated') {
          this.etag = null
          void this.refreshAll().catch(() => {})
        } else if (parsed.type === 'CircuitBreakerTripped') {
          this.etag = null
          const trip = parsed.payload as TripEvent
          for (const listener of this.tripListeners) {
            listener(trip)
          }
          void this.refreshAll().catch(() => {})
        }
      } catch {
        // ignore keep-alive or non-JSON frames
      }
    }
    this.eventSource = es
  }

  /** Registers a listener fired whenever the cached flags change (including live SSE rollbacks). */
  onChange(listener: FlagsChangedListener): () => void {
    this.changeListeners.add(listener)
    return () => {
      this.changeListeners.delete(listener)
    }
  }

  /** Registers a listener fired immediately when the SLO circuit breaker trips. */
  onCircuitBreakerTrip(listener: TripListener): () => void {
    this.tripListeners.add(listener)
    return () => {
      this.tripListeners.delete(listener)
    }
  }

  /** Closes the SSE connection and releases listeners. */
  close(): void {
    this.eventSource?.close()
    this.eventSource = null
    this.changeListeners.clear()
    this.tripListeners.clear()
  }
}
