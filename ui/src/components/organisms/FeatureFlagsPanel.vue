<script setup lang="ts">
import { ref } from 'vue'
import type { FeatureFlag } from '../../types/chaos'
import BaseButton from '../atoms/BaseButton.vue'
import BaseCard from '../atoms/BaseCard.vue'
import BaseInput from '../atoms/BaseInput.vue'
import FeatureFlagRow from '../molecules/FeatureFlagRow.vue'

defineProps<{
  flags: FeatureFlag[]
  saving: boolean
}>()

const emit = defineEmits<{
  sync: []
  toggle: [index: number]
  updateRollout: [index: number, rollout: number]
  remove: [index: number]
  add: [flag: FeatureFlag]
}>()

const newFlagKey = ref('')
const newFlagTargetKey = ref('')
const newFlagRollout = ref<number | string>(100)

function onAdd() {
  const key = newFlagKey.value.trim()
  if (!key) return
  const target = newFlagTargetKey.value.trim()
  emit('add', {
    key,
    enabled: true,
    rollout_percentage: Number(newFlagRollout.value),
    target_key: target ? target : null,
  })
  newFlagKey.value = ''
  newFlagTargetKey.value = ''
}
</script>

<template>
  <BaseCard :title="`FEATURE FLAGS (${flags.length})`">
    <template #actions>
      <BaseButton :disabled="saving" @click="emit('sync')">
        {{ saving ? 'SAVING...' : 'SYNC' }}
      </BaseButton>
    </template>

    <div>
      <FeatureFlagRow v-for="(flag, i) in flags" :key="flag.key" :flag="flag" @toggle="emit('toggle', i)"
        @update-rollout="emit('updateRollout', i, $event)" @remove="emit('remove', i)" />
    </div>

    <form class="inline-form" @submit.prevent="onAdd">
      <BaseInput v-model="newFlagKey" placeholder="flag-key" />
      <BaseInput v-model="newFlagTargetKey" size="md" placeholder="header/cookie (opt)" />
      <BaseInput v-model="newFlagRollout" type="number" size="sm" :min="0" :max="100" />
      <BaseButton type="submit" variant="primary">+ FLAG</BaseButton>
    </form>
  </BaseCard>
</template>
