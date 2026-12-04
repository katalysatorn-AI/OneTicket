<script setup>
// The search box in the top bar: the top 5 matches as you type, and Enter
// (or "Search for more") opens the search page with the same query.
// Ctrl+K or / focuses it from anywhere.
import { ref, watch, onMounted, onUnmounted } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import { api } from '../api'
import SearchBox from './SearchBox.vue'

const router = useRouter()
const route = useRoute()
const q = ref('')
const results = ref(null)
const total = ref(0)
const loading = ref(false)
const box = ref(null)
let timer
let seq = 0

watch(q, (v) => {
  clearTimeout(timer)
  if (!v.trim()) {
    results.value = null
    return
  }
  loading.value = true
  timer = setTimeout(async () => {
    const mine = ++seq
    try {
      const r = await api.search(v, { limit: 5 })
      if (mine === seq) {
        results.value = r.hits
        total.value = r.total
      }
    } catch {
      if (mine === seq) results.value = []
    } finally {
      if (mine === seq) loading.value = false
    }
  }, 150)
})

function choose(hit) {
  router.push(hit.url)
  q.value = ''
}

function searchMore() {
  router.push({ path: '/search', query: { q: q.value } })
  q.value = ''
}

// Ctrl/Cmd+K anywhere, or / when not typing in a field.
function onKey(e) {
  const typing = e.target.closest?.('input, textarea, select, [contenteditable="true"], .cm-editor')
  if ((e.key === 'k' && (e.ctrlKey || e.metaKey)) || (e.key === '/' && !typing)) {
    e.preventDefault()
    box.value?.focus()
  }
}
onMounted(() => window.addEventListener('keydown', onKey))
onUnmounted(() => window.removeEventListener('keydown', onKey))
</script>

<template>
  <SearchBox v-if="route.path !== '/search'" ref="box" v-model="q" class="global-search" placeholder="Search everything (Ctrl+K)"
             :results="results" :total="total" :loading="loading" more @choose="choose" @submit="searchMore" />
</template>
