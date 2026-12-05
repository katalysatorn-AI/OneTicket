<script setup>
import { ref, watch } from 'vue'
import ContactPicker from './ContactPicker.vue'

// Picks the affected users / callers for a ticket. v-model is an array of
// contact objects ({ id, name, email }), in order. Each one can be removed;
// the search box below adds more (or creates a new contact).
const model = defineModel({ type: Array, default: () => [] })

// The single picker adds one contact at a time, then is cleared again.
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
        <span>{{ c.name }}<span v-if="c.email" class="muted"> &lt;{{ c.email }}&gt;</span><span v-else class="muted"> (no email)</span></span>
        <button type="button" class="link" :aria-label="`Remove ${c.name}`" @click="remove(c)">×</button>
      </li>
    </ul>
    <ContactPicker v-model="adding" />
  </div>
</template>
