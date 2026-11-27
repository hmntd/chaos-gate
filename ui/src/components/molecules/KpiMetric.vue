<script setup lang="ts">
withDefaults(
  defineProps<{
    label: string
    value: string | number
    tone?: 'default' | 'metric' | 'danger' | 'warn'
  }>(),
  {
    tone: 'default',
  },
)
</script>

<template>
  <span class="kpi">
    <span class="text-muted">{{ label }}</span>
    <span :class="tone !== 'default' ? `text-${tone}` : undefined">{{ value }}</span>
  </span>
</template>
