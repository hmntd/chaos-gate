<script setup lang="ts">
import type { RuleHistoryEntry } from '../../types/chaos'
import BaseButton from '../atoms/BaseButton.vue'
import BaseCard from '../atoms/BaseCard.vue'
import HistoryEntryAccordion from '../molecules/HistoryEntryAccordion.vue'

defineProps<{
  entries: RuleHistoryEntry[]
  rollingBackId: number | null
}>()

const emit = defineEmits<{
  refresh: []
  rollback: [id: number]
}>()
</script>

<template>
  <BaseCard :title="`RULE HISTORY & ONE-CLICK ROLLBACK (${entries.length})`" full>
    <template #actions>
      <BaseButton @click="emit('refresh')">REFRESH</BaseButton>
    </template>

    <div v-if="entries.length">
      <HistoryEntryAccordion v-for="(entry, idx) in entries.slice(0, 10)" :key="entry.id" :entry="entry"
        :is-current="idx === 0" :restoring="rollingBackId === entry.id" @rollback="emit('rollback', $event)" />
    </div>
    <div v-else class="empty-hint">No saved config snapshots yet.</div>
  </BaseCard>
</template>
