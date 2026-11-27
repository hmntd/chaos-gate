<script setup lang="ts">
const props = withDefaults(
  defineProps<{
    modelValue: string | number
    type?: 'text' | 'number' | 'password'
    size?: 'default' | 'sm' | 'md' | 'wide'
    placeholder?: string
    min?: number | string
    max?: number | string
    step?: number | string
  }>(),
  {
    type: 'text',
    size: 'default',
  },
)

const emit = defineEmits<{
  'update:modelValue': [value: string | number]
  change: [value: string | number]
}>()

function parseValue(raw: string): string | number {
  if (props.type === 'number') {
    const parsed = Number(raw)
    return Number.isNaN(parsed) ? 0 : parsed
  }
  return raw
}

function onInput(ev: Event) {
  const target = ev.target as HTMLInputElement
  emit('update:modelValue', parseValue(target.value))
}

function onChange(ev: Event) {
  const target = ev.target as HTMLInputElement
  emit('change', parseValue(target.value))
}
</script>

<template>
  <input :type="type" :value="modelValue" :placeholder="placeholder" :min="min" :max="max" :step="step" class="input"
    :class="size !== 'default' ? `input--${size}` : undefined" @input="onInput" @change="onChange" />
</template>
