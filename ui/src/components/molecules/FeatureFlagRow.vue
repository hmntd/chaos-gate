<script setup lang="ts">
import type { FeatureFlag } from '../../types/chaos'
import BaseButton from '../atoms/BaseButton.vue'
import BaseInput from '../atoms/BaseInput.vue'

defineProps<{
  flag: FeatureFlag
}>()

const emit = defineEmits<{
  toggle: []
  updateRollout: [rollout: number]
  remove: []
}>()
</script>

<template>
  <div class="row">
    <BaseButton :variant="flag.enabled ? 'primary' : 'default'" @click="emit('toggle')">
      {{ flag.enabled ? 'ON' : 'OFF' }}
    </BaseButton>
    <div class="flag-info">
      <span class="row__key">{{ flag.key }}</span>
      <span class="text-muted text-tiny">key: {{ flag.target_key || 'x-user-id' }}</span>
    </div>
    <BaseInput :model-value="flag.rollout_percentage" type="number" size="sm" :min="0" :max="100"
      @change="emit('updateRollout', Number($event))" />
    <span class="text-muted">%</span>
    <BaseButton variant="danger" @click="emit('remove')">x</BaseButton>
  </div>
</template>
