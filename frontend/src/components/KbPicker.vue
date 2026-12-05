<script setup>
// "Insert article" on the note form: search the knowledge base and emit the
// chosen article's markdown link (kb.js).
import { ref, watch } from 'vue'
import { api } from '../api'
import { kbMarkdown } from '../kb'

const props = defineProps({ portalUrl: { type: String, default: null } })
const emit = defineEmits(['insert'])
const open = ref(false)
const q = ref('')
const results = ref([])
let timer

watch([q, open], () => {
  if (!open.value) return
  clearTimeout(timer)
  timer = setTimeout(async () => {
    results.value = await api.kbArticles(q.value, 'published').catch(() => [])
  }, 200)
})

function pick(a) {
  emit('insert', kbMarkdown(a, props.portalUrl, window.location.origin))
  open.value = false
  q.value = ''
}
</script>

<template>
  <span class="kb-picker">
    <button type="button" class="secondary small" @click="open = !open">Insert article</button>
    <div v-if="open" class="card stack kb-picker-panel">
      <input v-model="q" type="search" placeholder="Search published articles…" aria-label="Search articles" />
      <button v-for="a in results.slice(0, 8)" :key="a.id" type="button" class="link-button" @click="pick(a)">
        <span class="mono muted">{{ a.id }}</span> {{ a.title }}
        <span v-if="a.audience === 'internal'" class="muted small">(staff only)</span>
      </button>
      <span v-if="!results.length" class="muted small">No published article matches.</span>
    </div>
  </span>
</template>
