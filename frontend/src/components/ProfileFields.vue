<script setup>
import { PROFILE_FIELDS } from '../api'
defineProps({ modelValue: Object })
</script>

<template>
  <div class="grid2">
    <label v-for="f in PROFILE_FIELDS" :key="f.key">
      {{ f.label }}
      <input v-model="modelValue[f.key]" :type="f.type || 'text'" />
    </label>
  </div>
</template>
