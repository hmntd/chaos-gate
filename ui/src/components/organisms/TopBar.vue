<script setup lang="ts">
import BaseBadge from '../atoms/BaseBadge.vue'
import BaseButton from '../atoms/BaseButton.vue'
import BrandLogo from '../atoms/BrandLogo.vue'
import StatusDot from '../atoms/StatusDot.vue'

defineProps<{
  sseConnected: boolean
  demoRunning: boolean
  demoBusy: boolean
  authRequired: boolean
  statusMsg: string
}>()

const emit = defineEmits<{
  toggleDemo: []
}>()
</script>

<template>
  <header class="topbar">
    <div class="brand">
      <BrandLogo />
      <span>CHAOS-GATE</span>
      <span class="text-muted">// CONTROL PLANE</span>
      <StatusDot :live="sseConnected" />
    </div>
    <div class="topbar__meta">
      <BaseButton :variant="demoRunning ? 'danger' : 'primary'" :disabled="demoBusy || authRequired"
        @click="emit('toggleDemo')">
        {{ demoRunning ? 'STOP DEMO' : 'START DEMO' }}
      </BaseButton>
      <BaseBadge :tone="sseConnected ? 'ok' : 'warn'">
        SSE: {{ sseConnected ? 'LIVE' : 'RECONNECTING' }}
      </BaseBadge>
      <BaseBadge v-if="statusMsg" tone="ok">{{ statusMsg }}</BaseBadge>
    </div>
  </header>
</template>
