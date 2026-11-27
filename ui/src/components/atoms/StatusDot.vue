<script setup lang="ts">
defineProps<{
  live: boolean
}>()
</script>

<template>
  <span class="dot" :class="{ 'dot--live': live }"></span>
</template>
