<script setup>
import { ref, watch } from 'vue'
import CiPicker from './CiPicker.vue'

// Picks the CIs a ticket is about. v-model is an array of CI objects
// ({ id, name, status }), in order. Each one can be removed; the search box
// adds more. Retired CIs aren't offered (they can't be added to tickets).
const model = defineModel({ type: Array, default: () => [] })

const adding = ref(null)
watch(adding, (c) => {
  if (!c) return
  if (!model.value.some((x) => x.id === c.id)) model.value = [...model.value, c]
  adding.value = null
})

const remove = (c) => (model.value = model.value.filter((x) => x.id !== c.id))
</script>

<template>
  <div class="stack contacts-picker">
    <ul v-if="model.length" class="chips">
      <li v-for="c in model" :key="c.id" class="chip">
        <RouterLink :to="`/cis/${c.id}`" class="mono">{{ c.id }}</RouterLink>
        <span>{{ c.name }}<span v-if="c.status === 'retired'" class="muted"> (retired)</span></span>
        <button type="button" class="link" :aria-label="`Remove ${c.id}`" @click="remove(c)">×</button>
      </li>
    </ul>
    <CiPicker v-model="adding" hide-retired />
  </div>
</template>
