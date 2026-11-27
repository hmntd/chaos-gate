<script setup lang="ts">
import { ref } from 'vue'
import BaseButton from '../atoms/BaseButton.vue'
import BaseCard from '../atoms/BaseCard.vue'
import BaseInput from '../atoms/BaseInput.vue'

const props = defineProps<{
  initialToken: string
}>()

const emit = defineEmits<{
  unlock: [token: string]
}>()

const tokenInput = ref(props.initialToken)

function onSubmit() {
  emit('unlock', String(tokenInput.value))
}
</script>

<template>
  <BaseCard title="ADMIN AUTHENTICATION REQUIRED" tone="warn">
    <template #actions>
      <span class="text-warn">401 UNAUTHORIZED</span>
    </template>
    <form class="inline-form" @submit.prevent="onSubmit">
      <BaseInput v-model="tokenInput" type="password" size="wide" placeholder="Enter CHAOS_GATE_ADMIN_TOKEN" />
      <BaseButton type="submit" variant="primary">UNLOCK CONTROL PLANE</BaseButton>
    </form>
  </BaseCard>
</template>
