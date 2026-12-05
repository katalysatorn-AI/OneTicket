<script setup>
import { PROFILE_FIELDS } from '../api'
// locked: { fieldKey: 'reason shown as a hint' } for fields that can't be edited.
defineProps({ modelValue: Object, locked: { type: Object, default: () => ({}) } })
</script>

<template>
  <div class="grid2">
    <label v-for="f in PROFILE_FIELDS" :key="f.key">
      {{ f.label }}
      <span v-if="locked[f.key]" class="hint">{{ locked[f.key] }}</span>
      <input v-model="modelValue[f.key]" :type="f.type || 'text'" :disabled="!!locked[f.key]" />
    </label>
  </div>
</template>
