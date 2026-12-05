<script setup>
// The knowledge base's start page, or one folder (?folder=id): search, what's
// in the folder, and managing the folder.
import { ref, computed, inject, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api } from '../../api'
import { buildTree, folderOptions, folderTrail } from '../../kb'

const route = useRoute()
const router = useRouter()
const kb = inject('kb')
const folderId = computed(() => (route.query.folder ? Number(route.query.folder) : null))
const folders = computed(() => kb.data.value?.folders ?? [])
const folder = computed(() => folders.value.find((f) => f.id === folderId.value) ?? null)
const trail = computed(() => folderTrail(folders.value, folderId.value).reverse().map((id) => folders.value.find((f) => f.id === id)))

// What's directly in this folder (or at the top).
const here = computed(() => {
  if (!kb.data.value) return null
  const tree = buildTree(folders.value, kb.data.value.articles)
  if (folderId.value == null) return tree
  const find = (n) => n.folders.find((f) => f.id === folderId.value) ?? n.folders.map(find).find(Boolean)
  return find(tree) ?? { folders: [], articles: [] }
})

const q = ref('')
const status = ref('')
const results = ref(null)
const error = ref('')
let timer
watch([q, status], () => {
  clearTimeout(timer)
  if (!q.value.trim() && !status.value) return (results.value = null)
  timer = setTimeout(async () => {
    try {
      results.value = await api.kbArticles(q.value, status.value)
    } catch (e) {
      error.value = e.message
    }
  }, 250)
})

// Folder actions.
const editing = ref(null) // { name, parent_id } for the open folder, or a new one
const creating = ref(false)
function startNew() {
  creating.value = true
  editing.value = { name: '', parent_id: folderId.value }
}
function startEdit() {
  creating.value = false
  editing.value = { name: folder.value.name, parent_id: folder.value.parent_id }
}
const parentOptions = computed(() => folderOptions(folders.value, creating.value ? null : folderId.value))
async function saveFolder() {
  error.value = ''
  try {
    const f = creating.value ? await api.createKbFolder(editing.value) : await api.updateKbFolder(folderId.value, editing.value)
    editing.value = null
    await kb.reload()
    router.push(`/kb?folder=${f.id}`)
  } catch (e) {
    error.value = e.message
  }
}
async function removeFolder() {
  if (!confirm(`Delete the folder “${folder.value.name}”?`)) return
  error.value = ''
  try {
    const parent = folder.value.parent_id
    await api.deleteKbFolder(folderId.value)
    await kb.reload()
    router.push(parent ? `/kb?folder=${parent}` : '/kb')
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <div class="stack">
    <div class="row between">
      <h1 v-if="folder">📁 {{ folder.name }}</h1>
      <h1 v-else>Knowledge base</h1>
      <div class="row">
        <RouterLink :to="folderId ? `/kb/new?folder=${folderId}` : '/kb/new'" class="button">New article</RouterLink>
        <button type="button" class="secondary" @click="startNew">New folder</button>
      </div>
    </div>
    <p v-if="trail.length > 1" class="muted small">
      <template v-for="(f, i) in trail.slice(0, -1)" :key="f.id"><RouterLink :to="`/kb?folder=${f.id}`">{{ f.name }}</RouterLink>{{ i < trail.length - 2 ? ' / ' : '' }}</template>
    </p>
    <p v-if="!folder" class="muted small">
      Articles for resolvers and users, in folders. Published articles for everyone also show on the service portal;
      insert one into a note with <em>Insert article</em>.
    </p>

    <form v-if="editing" class="card stack" @submit.prevent="saveFolder">
      <strong>{{ creating ? 'New folder' : 'Change folder' }}</strong>
      <label>Name <input v-model="editing.name" required maxlength="80" /></label>
      <label>Inside
        <select v-model="editing.parent_id">
          <option :value="null">(top level)</option>
          <option v-for="o in parentOptions" :key="o.id" :value="o.id">{{ '  '.repeat(o.depth) }}{{ o.name }}</option>
        </select>
      </label>
      <div class="row">
        <button>Save</button>
        <button type="button" class="secondary" @click="editing = null">Cancel</button>
      </div>
    </form>
    <div v-else-if="folder" class="row small">
      <button type="button" class="secondary small" @click="startEdit">Rename or move</button>
      <button type="button" class="secondary small" @click="removeFolder">Delete folder</button>
    </div>
    <p v-if="error" class="error">{{ error }}</p>

    <div class="row">
      <input v-model="q" type="search" placeholder="Search all articles, or KB00001…" aria-label="Search articles" />
      <select v-model="status" aria-label="Status" style="width:auto">
        <option value="">All</option>
        <option value="published">Published</option>
        <option value="draft">Drafts</option>
      </select>
    </div>

    <template v-if="results">
      <RouterLink v-for="a in results" :key="a.id" :to="`/kb/${a.id}`" class="card stack kb-item">
        <div class="row between">
          <strong><span class="mono muted">{{ a.id }}</span> {{ a.title }}</strong>
          <span class="row small">
            <span v-if="a.status === 'draft'" class="badge blocked">Draft</span>
            <span v-if="a.audience === 'internal'" class="badge">Staff only</span>
          </span>
        </div>
        <span v-if="a.folder" class="muted small">📁 {{ a.folder }}</span>
        <span v-if="a.excerpt" class="small">{{ a.excerpt }}</span>
      </RouterLink>
      <p v-if="!results.length" class="muted">No article matches.</p>
    </template>
    <template v-else-if="here">
      <RouterLink v-for="f in here.folders" :key="`f${f.id}`" :to="`/kb?folder=${f.id}`" class="card kb-item">📁 {{ f.name }}</RouterLink>
      <RouterLink v-for="a in here.articles" :key="a.id" :to="`/kb/${a.id}`" class="card kb-item row between">
        <span><span class="mono muted">{{ a.id }}</span> {{ a.title }}</span>
        <span class="row small">
          <span v-if="a.status === 'draft'" class="badge blocked">Draft</span>
          <span v-if="a.audience === 'internal'" class="badge">Staff only</span>
        </span>
      </RouterLink>
      <p v-if="!here.folders.length && !here.articles.length" class="muted">This folder is empty.</p>
    </template>
  </div>
</template>
