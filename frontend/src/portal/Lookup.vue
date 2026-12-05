<script setup>
import { ref, watch } from 'vue'

// Picks a person or a Configuration Item for a form variable. v-model is
// the id; `search(q)` returns [{ id, name }].
const model = defineModel({ default: '' })
const props = defineProps({ search: { type: Function, required: true }, placeholder: { type: String, default: 'Search…' } })

const q = ref('')
const results = ref([])
const picked = ref(null)
let timer
watch(q, (text) => {
  clearTimeout(timer)
  if (!text.trim()) return (results.value = [])
  timer = setTimeout(async () => {
    const found = await props.search(text).catch(() => [])
    if (text === q.value) results.value = found
  }, 200)
})
function pick(r) {
  picked.value = r
  model.value = r.id
  q.value = ''
  results.value = []
}
function clear() {
  picked.value = null
  model.value = ''
}
</script>

<template>
  <div class="picker">
    <div v-if="picked && model" class="row">
      <span>{{ picked.name }}</span>
      <button type="button" class="link" @click="clear">Change</button>
    </div>
    <template v-else>
      <input v-model="q" type="search" :placeholder="placeholder" @keydown.enter.prevent />
      <ul v-if="results.length" class="picker-results">
        <li v-for="r in results" :key="r.id"><button type="button" class="link" @click="pick(r)">{{ r.name }}</button></li>
      </ul>
    </template>
  </div>
</template>
