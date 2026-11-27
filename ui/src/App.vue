<script setup lang="ts">
import AdminAuthBanner from './components/organisms/AdminAuthBanner.vue'
import ChaosRulesPanel from './components/organisms/ChaosRulesPanel.vue'
import FeatureFlagsPanel from './components/organisms/FeatureFlagsPanel.vue'
import RuleHistoryPanel from './components/organisms/RuleHistoryPanel.vue'
import SloPolicyPanel from './components/organisms/SloPolicyPanel.vue'
import TelemetryPanel from './components/organisms/TelemetryPanel.vue'
import TopBar from './components/organisms/TopBar.vue'
import { useChaosGate } from './composables/useChaosGate'

const {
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
} = useChaosGate()
</script>

<template>
  <div class="shell">
    <TopBar :sse-connected="sseConnected" :demo-running="demoRunning" :demo-busy="demoBusy"
      :auth-required="authRequired" :status-msg="statusMsg" @toggle-demo="toggleDemo" />

    <AdminAuthBanner v-if="authRequired" :initial-token="adminToken" @unlock="unlockWithToken" />

    <main v-else class="grid">
      <TelemetryPanel :telemetry="telemetry" :slo="slo" :samples="latencySamples" :reports="reports" />

      <FeatureFlagsPanel :flags="config.flags" :saving="saving" @sync="saveConfig" @toggle="toggleFlag"
        @update-rollout="updateFlagRollout" @remove="removeFlag" @add="addFlag" />

      <SloPolicyPanel :slo="slo" :saving="savingSlo" @apply="saveSlo" />

      <ChaosRulesPanel :rules="config.chaos_rules" @add="addChaosRule" @remove="removeChaosRule" />

      <RuleHistoryPanel :entries="history" :rolling-back-id="rollingBackId" @refresh="fetchHistory"
        @rollback="rollbackTo" />
    </main>
  </div>
</template>
