<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'

// Picks one CI. v-model is a CI object ({ id, name, kind, status }) or null.
// Typing searches CIs by name, or by ID ("CI00001"). `exclude` hides one CI
// (e.g. the CI being edited, which can't be its own parent). Retired CIs
// are left out with `hide-retired`: they can't get new tickets or children.
const model = defineModel({ default: null })
const props = defineProps({
  exclude: { type: String, default: '' },
  placeholder: { type: String, default: 'Search Configuration Items by name or ID…' },
  hideRetired: { type: Boolean, default: false },
})

const query = ref('')
const results = ref([])
const searched = ref('')
const changing = ref(false)

let timer
watch(query, (q) => {
  clearTimeout(timer)
  if (!q.trim()) {
    results.value = []
    searched.value = ''
    return
  }
  timer = setTimeout(async () => {
    const found = await api.cis({ q }).catch(() => [])
    if (q !== query.value) return // a newer search is on its way
    results.value = found
      .filter((c) => c.id !== props.exclude && !(props.hideRetired && c.status === 'retired'))
      .slice(0, 8)
    searched.value = q
  }, 200)
})

function pick(c) {
  model.value = { id: c.id, name: c.name, kind: c.kind, status: c.status }
  query.value = ''
  changing.value = false
}
</script>

<template>
  <div class="picker">
    <div v-if="model && !changing" class="row">
      <span><span class="mono">{{ model.id }}</span> {{ model.name }}</span>
      <button type="button" class="link" @click="changing = true">Change</button>
      <button type="button" class="link" @click="model = null">Remove</button>
    </div>
    <template v-else>
      <div class="row">
        <input v-model="query" type="search" :placeholder="placeholder" @keydown.enter.prevent />
        <button v-if="changing" type="button" class="link" @click="changing = false; query = ''">Cancel</button>
      </div>
      <ul v-if="query.trim() && searched" class="picker-results">
        <li v-for="c in results" :key="c.id">
          <button type="button" class="link" @click="pick(c)"><span class="mono">{{ c.id }}</span> {{ c.name }}</button>
          <span class="muted small">{{ [c.kind, c.status !== 'active' ? c.status : ''].filter(Boolean).join(' · ') }}</span>
        </li>
        <li v-if="!results.length" class="muted">No Configuration Items match “{{ searched.trim() }}”.</li>
      </ul>
    </template>
  </div>
</template>
