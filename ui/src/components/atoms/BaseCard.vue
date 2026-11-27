<script setup lang="ts">
withDefaults(
  defineProps<{
    title: string
    full?: boolean
    tone?: 'default' | 'warn'
  }>(),
  {
    full: false,
    tone: 'default',
  },
)
</script>

<template>
  <section class="card" :class="{
    'card--full': full,
    'card--warn': tone === 'warn',
  }">
    <div class="card__head">
      <h2>{{ title }}</h2>
      <slot name="actions" />
    </div>
    <slot />
  </section>
</template>
