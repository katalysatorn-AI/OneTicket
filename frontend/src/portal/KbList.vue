<script setup>
// Help articles on the service portal: published, public knowledge base
// articles (backend kb.rs), by category, with search.
import { ref, computed, watch } from 'vue'
import { portalApi } from './api'

const q = ref('')
const articles = ref(null)
const error = ref('')
let timer
watch(q, () => {
  clearTimeout(timer)
  timer = setTimeout(async () => {
    try {
      articles.value = await portalApi.kbArticles(q.value)
    } catch (e) {
      error.value = e.message
    }
  }, 250)
}, { immediate: true })

const groups = computed(() => {
  const by = new Map()
  for (const a of articles.value ?? []) {
    const k = a.category || 'Other'
    if (!by.has(k)) by.set(k, [])
    by.get(k).push(a)
  }
  // Searching keeps the best matches first; browsing groups by category.
  if (q.value.trim()) return [{ category: '', items: articles.value ?? [] }]
  return [...by].sort(([a], [b]) => (a === 'Other') - (b === 'Other') || a.localeCompare(b)).map(([category, items]) => ({ category, items }))
})
</script>

<template>
  <div class="stack">
    <div class="row between">
      <h1>Help articles</h1>
      <input v-model="q" type="search" placeholder="Search help…" aria-label="Search help articles" class="portal-search" />
    </div>
    <p v-if="error" class="error">{{ error }}</p>
    <p v-else-if="!articles" class="muted">Loading…</p>
    <template v-else>
      <section v-for="g in groups" :key="g.category" class="stack">
        <h2 v-if="g.category" class="portal-category">{{ g.category }}</h2>
        <RouterLink v-for="a in g.items" :key="a.id" :to="`/kb/${a.id}`" class="card portal-card">
          <strong>{{ a.title }}</strong>
          <span v-if="a.excerpt" class="muted small">{{ a.excerpt }}</span>
        </RouterLink>
      </section>
      <p v-if="!articles.length" class="muted">{{ q ? `No article matches “${q}”.` : 'No help articles yet.' }}</p>
      <p class="muted small">Didn't find it? <RouterLink to="/">Raise a request</RouterLink>.</p>
    </template>
  </div>
</template>
