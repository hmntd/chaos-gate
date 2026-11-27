<script setup lang="ts">
withDefaults(
  defineProps<{
    tone?: 'default' | 'ok' | 'warn' | 'danger'
  }>(),
  {
    tone: 'default',
  },
)
</script>

<template>
  <span class="badge" :class="tone !== 'default' ? `badge--${tone}` : undefined">
    <slot />
  </span>
</template>
