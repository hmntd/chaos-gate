<script setup lang="ts">
import type { RouteMetrics, SloPolicy } from '../../types/chaos'

defineProps<{
  metrics: RouteMetrics
  slo: SloPolicy
}>()
</script>

<template>
  <div class="route-row">
    <span class="row__key">{{ metrics.route }}</span>
    <span>{{ metrics.requests }}</span>
    <span>{{ metrics.rps.toFixed(1) }}</span>
    <span :class="metrics.p95_ms > slo.max_p95_ms ? 'text-danger' : 'text-metric'">
      {{ metrics.p95_ms.toFixed(1) }} ms
    </span>
    <span :class="metrics.error_rate > slo.max_error_rate ? 'text-danger' : undefined">
      {{ (metrics.error_rate * 100).toFixed(1) }}%
    </span>
    <span :class="metrics.fault_injected > 0 ? 'text-warn' : 'text-muted'">
      {{ metrics.fault_injected }}
    </span>
  </div>
</template>
