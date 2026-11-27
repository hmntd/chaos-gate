<script setup lang="ts">
import { reactive, watch } from 'vue'
import type { SloPolicy } from '../../types/chaos'
import BaseButton from '../atoms/BaseButton.vue'
import BaseCard from '../atoms/BaseCard.vue'
import BaseInput from '../atoms/BaseInput.vue'
import FormField from '../molecules/FormField.vue'

const props = defineProps<{
  slo: SloPolicy
  saving: boolean
}>()

const emit = defineEmits<{
  apply: [policy: SloPolicy]
}>()

const draft = reactive<SloPolicy>({ ...props.slo })

watch(
  () => props.slo,
  (next) => {
    Object.assign(draft, next)
  },
  { deep: true },
)

function onSubmit() {
  emit('apply', { ...draft })
}
</script>

<template>
  <BaseCard title="SLO CIRCUIT BREAKER POLICY">
    <template #actions>
      <BaseButton variant="primary" :disabled="saving" @click="onSubmit">
        {{ saving ? 'SAVING...' : 'APPLY SLO' }}
      </BaseButton>
    </template>

    <form class="slo-grid" @submit.prevent="onSubmit">
      <FormField label="MAX ERROR RATE (0-1)">
        <BaseInput :model-value="draft.max_error_rate" type="number" :step="0.05" :min="0" :max="1"
          @update:model-value="draft.max_error_rate = Number($event)" />
      </FormField>
      <FormField label="MAX P95 LATENCY (MS)">
        <BaseInput :model-value="draft.max_p95_ms" type="number" :step="50" :min="10"
          @update:model-value="draft.max_p95_ms = Number($event)" />
      </FormField>
      <FormField label="MIN REQUESTS">
        <BaseInput :model-value="draft.min_requests" type="number" :min="1"
          @update:model-value="draft.min_requests = Number($event)" />
      </FormField>
      <FormField label="WINDOW (SECS)">
        <BaseInput :model-value="draft.window_secs" type="number" :min="1"
          @update:model-value="draft.window_secs = Number($event)" />
      </FormField>
    </form>
  </BaseCard>
</template>
