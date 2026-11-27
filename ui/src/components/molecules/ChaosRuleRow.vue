<script setup lang="ts">
import type { ChaosRule } from '../../types/chaos'
import BaseButton from '../atoms/BaseButton.vue'

defineProps<{
  rule: ChaosRule
}>()

const emit = defineEmits<{
  remove: []
}>()
</script>

<template>
  <div class="row">
    <span class="row__key">{{ rule.route_prefix }}</span>
    <span class="text-muted">
      delay={{ rule.fixed_delay_ms }}ms + [{{ rule.jitter_range_ms[0] }}..{{ rule.jitter_range_ms[1] }}]ms
    </span>
    <span v-if="rule.http_status_override" class="text-warn">
      HTTP {{ rule.http_status_override }} @ {{ (rule.failure_rate * 100).toFixed(0) }}%
    </span>
    <BaseButton variant="danger" @click="emit('remove')">REMOVE</BaseButton>
  </div>
</template>
