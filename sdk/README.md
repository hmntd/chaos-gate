# `@chaos-gate/sdk`

Lightweight, zero-dependency TypeScript/JavaScript client SDK for **chaos-gate** using the **OpenFeature Remote Evaluation Protocol (OFREP v1)** + **Server-Sent Events (SSE)** for instant circuit-breaker rollback propagation.

## Quick Start

```ts
import { ChaosGateClient } from './src/index'

const flags = new ChaosGateClient({
  baseUrl: 'http://localhost:3000',
  context: { targetingKey: 'user-42' },
})

await flags.init()

// Sub-millisecond synchronous read from local cache
if (flags.getBoolean('new-checkout-v2', false)) {
  console.log('Serving checkout v2')
}

// React immediately when a flag is toggled or rolled back by the SLO circuit breaker
flags.onChange((allFlags) => {
  console.log('Updated flags:', allFlags)
})

flags.onCircuitBreakerTrip((trip) => {
  console.warn(`Circuit breaker tripped on ${trip.route}: ${trip.reason}`)
})
```
