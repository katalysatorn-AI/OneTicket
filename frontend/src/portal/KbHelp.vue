<script setup>
// Help articles on the service portal: published, public knowledge base
// articles (backend kb.rs) in their folders, with search, and the open article.
import { ref, computed, watch } from 'vue'
import { portalApi } from './api'
import { renderMarkdown } from '../markdown'
import { buildTree, folderTrail } from '../kb'
import KbTree from '../components/KbTree.vue'

const props = defineProps({ id: { type: String, default: '' } })
const data = ref(null)
const article = ref(null)
const error = ref('')
const open = ref(new Set())
portalApi.kbTree().then((d) => (data.value = d)).catch((e) => (error.value = e.message))
const tree = computed(() => data.value && buildTree(data.value.folders, data.value.articles))

watch(() => props.id, async (id) => {
  article.value = null
  error.value = ''
  if (!id) return
  try {
    article.value = await portalApi.kbArticle(id)
  } catch (e) {
    error.value = e.status === 404 ? "This article doesn't exist or isn't available." : e.message
  }
}, { immediate: true })

// Open the folders down to the article, and every folder at first.
watch([data, () => props.id], () => {
  if (!data.value) return
  if (!props.id) data.value.folders.filter((f) => f.parent_id == null).forEach((f) => open.value.add(f.id))
  const at = data.value.articles.find((a) => a.id === props.id)?.folder_id
  for (const id of folderTrail(data.value.folders, at)) open.value.add(id)
}, { immediate: true })
const toggle = (id) => (open.value.has(id) ? open.value.delete(id) : open.value.add(id))

const q = ref('')
const results = ref(null)
let timer
watch(q, () => {
  clearTimeout(timer)
  if (!q.value.trim()) return (results.value = null)
  timer = setTimeout(async () => (results.value = await portalApi.kbArticles(q.value).catch(() => [])), 250)
})
</script>

<template>
  <div class="kb-layout">
    <aside class="kb-side card">
      <input v-model="q" type="search" placeholder="Search help…" aria-label="Search help articles" />
      <KbTree v-if="tree" :node="tree" :open="open" :active="id || null" @toggle="toggle" />
      <p v-if="tree && !data.articles.length" class="muted small">No help articles yet.</p>
    </aside>
    <main class="kb-main stack">
      <template v-if="results">
        <h1>Search results</h1>
        <RouterLink v-for="a in results" :key="a.id" :to="`/kb/${a.id}`" class="card portal-card" @click="q = ''">
          <strong>{{ a.title }}</strong>
          <span v-if="a.folder" class="muted small">📁 {{ a.folder }}</span>
          <span v-if="a.excerpt" class="muted small">{{ a.excerpt }}</span>
        </RouterLink>
        <p v-if="!results.length" class="muted">No article matches “{{ q }}”.</p>
      </template>
      <p v-else-if="error" class="error">{{ error }}</p>
      <article v-else-if="article" class="card stack">
        <h1 class="card-title">{{ article.title }}</h1>
        <p class="muted small"><template v-if="article.folder">📁 {{ article.folder }} · </template>Updated {{ new Date(article.updated_at).toLocaleDateString(undefined, { dateStyle: 'medium' }) }}</p>
        <div class="markdown" v-html="renderMarkdown(article.body)" />
      </article>
      <template v-else-if="!id">
        <h1>Help articles</h1>
        <p class="muted">Pick an article on the left, or search for a few words like <em>vpn drops</em>.</p>
      </template>
      <p class="muted small">Didn't find it? <RouterLink to="/">Raise a request</RouterLink>.</p>
    </main>
  </div>
</template>
