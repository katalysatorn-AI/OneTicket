<script setup>
// The full search page. The query (with its inline filters) lives in the
// URL, so a search can be bookmarked or shared. Filters show as chips that
// can be removed; "Add filter" buttons start one in the box; tabs narrow to
// one kind of result.
import { ref, computed, watch, nextTick, onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, statusLabel } from '../api'
import SearchBox from '../components/SearchBox.vue'
import { FILTERS, KIND_LABELS, filtersIn, removeToken, wordsIn, highlight } from '../search'

const PAGE = 25
const route = useRoute()
const router = useRouter()
const q = ref(String(route.query.q ?? ''))
const result = ref(null)
const hits = ref([])
const loading = ref(false)
const error = ref('')
const box = ref(null)
let timer
let seq = 0

const chips = computed(() => filtersIn(q.value))
const words = computed(() => wordsIn(q.value))
const typeChip = computed(() => chips.value.find((c) => c.key === 'type' && !c.negate && !c.value.includes(',')))
const activeKind = computed(() => typeChip.value?.value.toLowerCase().replace(/s$/, '') ?? null)

async function run(offset = 0) {
  const mine = ++seq
  loading.value = true
  error.value = ''
  try {
    const r = await api.search(q.value, { limit: PAGE, offset })
    if (mine !== seq) return
    result.value = r
    hits.value = offset ? [...hits.value, ...r.hits] : r.hits
  } catch (e) {
    if (mine === seq) error.value = e.message
  } finally {
    if (mine === seq) loading.value = false
  }
}

watch(q, (v) => {
  clearTimeout(timer)
  timer = setTimeout(() => {
    router.replace({ query: v ? { q: v } : {} })
    run()
  }, 200)
})
// Arriving with a new query (from the top bar) while already here.
watch(() => route.query.q, (v) => {
  if ((v ?? '') !== q.value) q.value = String(v ?? '')
})
onMounted(() => {
  run()
  box.value?.focus(true)
})

function removeChip(chip) {
  q.value = removeToken(q.value, chip)
}

async function addFilter(key) {
  q.value = `${q.value.trim()} ${key}:`.trimStart()
  await nextTick()
  box.value.focus(true)
}

function setKind(kind) {
  let next = q.value
  for (const c of [...chips.value].reverse()) if (c.key === 'type') next = removeToken(next, c)
  q.value = kind ? `${next} type:${kind}`.trim() : next
}

function choose(hit) {
  router.push(hit.url)
}
</script>

<template>
  <div class="stack">
    <div class="row between">
      <h1 class="card-title">Search</h1>
      <RouterLink v-if="q.trim()" class="small" :to="{ path: '/tickets', query: { new_queue: q.trim() } }"
                  title="Save this search's tickets as a queue on the ticket list">Save as queue</RouterLink>
    </div>
    <SearchBox ref="box" v-model="q" placeholder="Search tickets, notes, contacts, people…  try assigned:me is:open" @submit="run()" />

    <div class="row wrap filters-bar">
      <span v-for="c in chips" :key="c.start" :class="['chip', { negate: c.negate }]">
        <span class="mono">{{ c.negate ? 'not ' : '' }}{{ c.key }}:</span> {{ c.value }}
        <button type="button" class="link chip-x" :aria-label="`Remove ${c.key} filter`" @click="removeChip(c)">×</button>
      </span>
      <details class="add-filter">
        <summary class="small">+ Add filter</summary>
        <div class="add-filter-menu">
          <button v-for="f in FILTERS" :key="f.key" type="button" class="link" @click="addFilter(f.key); $event.target.closest('details').open = false">
            <span class="mono">{{ f.key }}:</span> <span class="muted small">{{ f.hint }}</span>
          </button>
        </div>
      </details>
    </div>
    <p v-for="w in result?.warnings ?? []" :key="w" class="small warn">{{ w }}</p>

    <div v-if="result" class="tabs" role="tablist">
      <button type="button" role="tab" :aria-selected="!activeKind" :class="{ active: !activeKind }" @click="setKind(null)">
        All <span class="count">{{ activeKind ? '' : result.total }}</span>
      </button>
      <button v-for="(label, kind) in KIND_LABELS" v-show="result.counts[kind] || activeKind === kind" :key="kind" type="button" role="tab"
              :aria-selected="activeKind === kind" :class="{ active: activeKind === kind }" @click="setKind(kind)">
        {{ label }} <span class="count">{{ result.counts[kind] ?? 0 }}</span>
      </button>
    </div>

    <p v-if="error" class="error">{{ error }}</p>
    <ul class="results">
      <li v-for="h in hits" :key="`${h.kind}-${h.id}`">
        <div class="row">
          <span class="kind">{{ KIND_LABELS[h.kind] }}</span>
          <a :href="h.url" class="hit-title" @click.prevent="choose(h)">
            <template v-for="(p, j) in highlight(h.title, words)" :key="j"><mark v-if="p.hit">{{ p.text }}</mark><template v-else>{{ p.text }}</template></template>
          </a>
          <span v-if="h.status" :class="['badge', h.status]">{{ statusLabel(h.status) }}</span>
        </div>
        <div v-if="h.subtitle" class="muted small">{{ h.subtitle }}</div>
        <div v-if="h.snippet" class="small snippet">
          <template v-for="(p, j) in highlight(h.snippet, words)" :key="j"><mark v-if="p.hit">{{ p.text }}</mark><template v-else>{{ p.text }}</template></template>
        </div>
      </li>
      <li v-if="result && !hits.length && !loading" class="muted">
        Nothing matches.<template v-if="chips.length"> Try removing a filter.</template>
      </li>
    </ul>
    <div v-if="result && hits.length < result.total">
      <button type="button" :disabled="loading" @click="run(hits.length)">Show more ({{ result.total - hits.length }} left)</button>
    </div>

    <details class="card small search-help">
      <summary>Search tips</summary>
      <p>Words match fuzzily: typos and partial words still find things, and every word must match. Put <span class="mono">"quotes"</span> around a phrase to match it exactly, and <span class="mono">-word</span> to leave out anything containing it.</p>
      <p>Filters go right in the query: <span class="mono">assigned:blair</span>, <span class="mono">status:open,blocked</span> (comma means or),
        <span class="mono">contact:"Ann Lee"</span>, <span class="mono">-is:done</span> (minus means not), <span class="mono">after:7d</span>, <span class="mono">parent:TICK00012</span>.
        Type a filter name and a colon to pick a value.</p>
    </details>
  </div>
</template>
