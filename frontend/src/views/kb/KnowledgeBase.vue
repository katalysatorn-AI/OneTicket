<script setup>
// The knowledge base for staff (backend kb.rs): search, filter, add.
import { ref, watch } from 'vue'
import { api } from '../../api'

const q = ref('')
const status = ref('')
const articles = ref(null)
const error = ref('')
let timer

async function load() {
  try {
    articles.value = await api.kbArticles(q.value, status.value)
    error.value = ''
  } catch (e) {
    error.value = e.message
  }
}
watch([q, status], () => {
  clearTimeout(timer)
  timer = setTimeout(load, 250)
}, { immediate: true })

const when = (iso) => new Date(iso).toLocaleDateString(undefined, { dateStyle: 'medium' })
</script>

<template>
  <div class="stack">
    <div class="row between">
      <h1>Knowledge base</h1>
      <RouterLink to="/kb/new" class="button">New article</RouterLink>
    </div>
    <p class="muted small">
      Articles for resolvers and users. Published public articles also show on the service portal; insert one into a
      note with <em>Insert article</em>.
    </p>
    <div class="row">
      <input v-model="q" type="search" placeholder="Search articles, or KB00001…" aria-label="Search articles" />
      <select v-model="status" aria-label="Status" style="width:auto">
        <option value="">All</option>
        <option value="published">Published</option>
        <option value="draft">Drafts</option>
      </select>
    </div>
    <p v-if="error" class="error">{{ error }}</p>
    <p v-else-if="!articles" class="muted">Loading…</p>
    <template v-else>
      <RouterLink v-for="a in articles" :key="a.id" :to="`/kb/${a.id}`" class="card stack kb-item">
        <div class="row between">
          <strong><span class="mono muted">{{ a.id }}</span> {{ a.title }}</strong>
          <span class="row small">
            <span v-if="a.status === 'draft'" class="badge blocked">Draft</span>
            <span v-if="a.audience === 'internal'" class="badge">Internal</span>
            <span class="muted">{{ when(a.updated_at) }}</span>
          </span>
        </div>
        <span v-if="a.category" class="muted small">{{ a.category }}</span>
        <span v-if="a.excerpt" class="small">{{ a.excerpt }}</span>
      </RouterLink>
      <p v-if="!articles.length" class="muted">{{ q ? `No article matches “${q}”.` : 'No articles yet.' }}</p>
    </template>
  </div>
</template>
