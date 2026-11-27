<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{
  samples: number[]
  thresholdMs?: number
}>()

const chartMaxMs = computed(() => {
  const peak = props.samples.length ? Math.max(...props.samples) : 0
  return Math.max(peak * 1.15, 50)
})

const sparklinePoints = computed(() => {
  if (props.samples.length === 0) return ''
  const max = chartMaxMs.value
  const w = 360
  const h = 76
  return props.samples
    .map((v, i) => {
      const x = props.samples.length === 1 ? w : (i / (props.samples.length - 1)) * w
      const y = h - (v / max) * (h - 10) - 5
      return `${x.toFixed(1)},${y.toFixed(1)}`
    })
    .join(' ')
})

const thresholdY = computed(() => {
  const max = chartMaxMs.value
  if (!props.thresholdMs || props.thresholdMs <= 0 || props.thresholdMs > max) return null
  const h = 76
  return (h - (props.thresholdMs / max) * (h - 10) - 5).toFixed(1)
})
</script>

<template>
  <svg viewBox="0 0 360 76" class="sparkline" preserveAspectRatio="none">
    <line v-if="thresholdY !== null" x1="0" x2="360" :y1="thresholdY" :y2="thresholdY" stroke="#ef4444"
      stroke-width="0.8" stroke-dasharray="4 3" />
    <polyline v-if="sparklinePoints" fill="none" stroke="#22c55e" stroke-width="1.5" :points="sparklinePoints" />
  </svg>
</template>
