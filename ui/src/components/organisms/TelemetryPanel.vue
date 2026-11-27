<script setup lang="ts">
import type { ScanReport, SloPolicy, TelemetrySnapshot } from '../../types/chaos'
import BaseCard from '../atoms/BaseCard.vue'
import LatencySparkline from '../atoms/LatencySparkline.vue'
import KpiMetric from '../molecules/KpiMetric.vue'
import RouteMetricsRow from '../molecules/RouteMetricsRow.vue'
import TripReportRow from '../molecules/TripReportRow.vue'

defineProps<{
  telemetry: TelemetrySnapshot
  slo: SloPolicy
  samples: number[]
  reports: ScanReport[]
}>()
</script>

<template>
  <BaseCard :title="`LIVE LATENCY & SLO TELEMETRY (${slo.window_secs}S WINDOW)`" full>
    <template #actions>
      <div class="kpis">
        <KpiMetric label="P95" :value="`${telemetry.p95_ms.toFixed(1)} ms`" tone="metric" />
        <KpiMetric label="RPS" :value="telemetry.rps.toFixed(1)" />
        <KpiMetric label="ERR" :value="`${(telemetry.error_rate * 100).toFixed(1)}%`"
          :tone="telemetry.error_rate > 0 ? 'danger' : 'metric'" />
        <KpiMetric label="REQS" :value="telemetry.total_requests" />
      </div>
    </template>

    <LatencySparkline :samples="samples" :threshold-ms="slo.max_p95_ms" />

    <div v-if="telemetry.routes.length" class="route-table">
      <div class="route-row route-row--head">
        <span>ROUTE</span>
        <span>REQS</span>
        <span>RPS</span>
        <span>P95</span>
        <span>ERR %</span>
        <span>FAULTS</span>
      </div>
      <RouteMetricsRow v-for="r in telemetry.routes" :key="r.route" :metrics="r" :slo="slo" />
    </div>
    <div v-else class="empty-hint">
      Waiting for traffic... click <strong>START DEMO</strong> or send requests through port 3000.
    </div>

    <div v-if="reports.length">
      <div class="subhead">RECENT CIRCUIT-BREAKER TRIPS</div>
      <TripReportRow v-for="r in reports.slice(0, 5)" :key="r.id" :report="r" />
    </div>
  </BaseCard>
</template>
