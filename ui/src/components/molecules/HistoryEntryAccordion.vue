<script setup lang="ts">
import { ref } from 'vue'
import type { RuleHistoryEntry } from '../../types/chaos'
import BaseBadge from '../atoms/BaseBadge.vue'
import BaseButton from '../atoms/BaseButton.vue'

defineProps<{
  entry: RuleHistoryEntry
  isCurrent: boolean
  restoring: boolean
}>()

const emit = defineEmits<{
  rollback: [id: number]
}>()

const expanded = ref(false)
</script>

<template>
  <div class="history-item">
    <div class="row">
      <BaseButton @click="expanded = !expanded">
        {{ expanded ? 'HIDE' : 'INSPECT' }}
      </BaseButton>
      <BaseBadge :tone="isCurrent ? 'ok' : 'default'">#{{ entry.id }}</BaseBadge>
      <span class="text-muted">{{ entry.created_at }}</span>
      <span class="row__key">
        {{ entry.config.flags.length }} flag(s), {{ entry.config.chaos_rules.length }} chaos rule(s)
      </span>
      <span v-if="isCurrent" class="text-muted text-tiny">CURRENT</span>
      <BaseButton v-else variant="warn" :disabled="restoring" @click="emit('rollback', entry.id)">
        {{ restoring ? 'RESTORING...' : 'ROLLBACK' }}
      </BaseButton>
    </div>

    <div v-if="expanded" class="history-details">
      <div v-if="!entry.config.flags.length && !entry.config.chaos_rules.length" class="text-muted text-tiny">
        (empty config)
      </div>

      <div v-if="entry.config.flags.length" class="detail-group">
        <div class="detail-title">FLAGS</div>
        <div v-for="f in entry.config.flags" :key="f.key" class="detail-row">
          <span :class="f.enabled ? 'text-metric' : 'text-muted'">
            {{ f.enabled ? 'ON' : 'OFF' }}
          </span>
          <span>{{ f.key }}</span>
          <span class="text-muted">{{ f.rollout_percentage }}%</span>
          <span class="text-muted text-tiny">key={{ f.target_key || 'x-user-id' }}</span>
        </div>
      </div>

      <div v-if="entry.config.chaos_rules.length" class="detail-group">
        <div class="detail-title">CHAOS RULES</div>
        <div v-for="(r, rIdx) in entry.config.chaos_rules" :key="rIdx" class="detail-row">
          <span>{{ r.route_prefix }}</span>
          <span class="text-muted">
            delay={{ r.fixed_delay_ms }}ms + [{{ r.jitter_range_ms[0] }}..{{ r.jitter_range_ms[1] }}]ms
          </span>
          <span v-if="r.http_status_override" class="text-warn">
            HTTP {{ r.http_status_override }} @ {{ (r.failure_rate * 100).toFixed(0) }}%
          </span>
        </div>
      </div>
    </div>
  </div>
</template>
