<script setup lang="ts">
import type { ScanReport } from '../../types/chaos'

defineProps<{
  report: ScanReport
}>()
</script>

<template>
  <div class="row">
    <span class="text-danger">TRIP</span>
    <span>{{ report.route }}</span>
    <span class="text-muted">{{ report.reason }}</span>
    <span class="text-muted ml-auto">p95={{ report.p95_ms.toFixed(1) }}ms</span>
  </div>
</template>
