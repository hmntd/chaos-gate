<script setup lang="ts">
import { ref } from 'vue'
import type { ChaosRule } from '../../types/chaos'
import BaseButton from '../atoms/BaseButton.vue'
import BaseCard from '../atoms/BaseCard.vue'
import BaseInput from '../atoms/BaseInput.vue'
import ChaosRuleRow from '../molecules/ChaosRuleRow.vue'
import FormField from '../molecules/FormField.vue'

defineProps<{
  rules: ChaosRule[]
}>()

const emit = defineEmits<{
  add: [rule: ChaosRule]
  remove: [index: number]
}>()

const prefix = ref('/api/checkout')
const delay = ref<number | string>(150)
const jitterMin = ref<number | string>(0)
const jitterMax = ref<number | string>(25)
const status = ref<string | number>('503')
const failureRate = ref<number | string>(0.5)

function onAdd() {
  const trimmed = prefix.value.trim()
  if (!trimmed) return
  const rawStatus = String(status.value).trim()
  emit('add', {
    route_prefix: trimmed,
    fixed_delay_ms: Number(delay.value),
    jitter_range_ms: [Number(jitterMin.value), Number(jitterMax.value)],
    http_status_override: rawStatus ? Number(rawStatus) : null,
    failure_rate: Number(failureRate.value),
  })
}
</script>

<template>
  <BaseCard :title="`CHAOS RULE BUILDER (${rules.length})`" full>
    <form class="inline-form" @submit.prevent="onAdd">
      <FormField label="PREFIX">
        <BaseInput v-model="prefix" placeholder="/api/checkout" />
      </FormField>
      <FormField label="DELAY (MS)">
        <BaseInput v-model="delay" type="number" size="sm" :min="0" />
      </FormField>
      <FormField label="JITTER MIN/MAX">
        <div class="pair">
          <BaseInput v-model="jitterMin" type="number" size="sm" :min="0" />
          <BaseInput v-model="jitterMax" type="number" size="sm" :min="0" />
        </div>
      </FormField>
      <FormField label="STATUS">
        <BaseInput v-model="status" size="sm" placeholder="503" />
      </FormField>
      <FormField label="FAIL RATE (0-1)">
        <BaseInput v-model="failureRate" type="number" size="sm" :step="0.05" :min="0" :max="1" />
      </FormField>
      <BaseButton type="submit" variant="primary">+ INJECT RULE</BaseButton>
    </form>

    <div>
      <ChaosRuleRow v-for="(rule, i) in rules" :key="i" :rule="rule" @remove="emit('remove', i)" />
    </div>
  </BaseCard>
</template>
