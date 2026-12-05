<script setup>
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import { api, STATUSES, statusLabel } from '../api'
import { priorityLabel } from '../priority'
import { getPref, setPref } from '../prefs'
import { onTicketsChanged } from '../live'
import Modal from '../components/Modal.vue'
import TicketForm from '../components/TicketForm.vue'
import QueueEditor from '../components/QueueEditor.vue'
import { PAGE_SIZES, pageInfo, offsetOf, toggleSort, sortMark } from '../paging'
import { SLA_LABELS, relative } from '../sla'
import { ago } from '../home'

const router = useRouter()
const route = useRoute()
const tickets = ref([])
// Filters start from the user's saved preference and are saved when changed.
const FILTERS_KEY = 'ticketList.filters'
const saved = getPref(FILTERS_KEY) || {}
const status = ref(saved.status ?? '')
const priority = ref(saved.priority ?? '')
const topLevelOnly = ref(saved.topLevelOnly ?? true)
// Search syntax, e.g. `group:"Service Desk" assigned:me Berlin` (see Search).
const text = ref(saved.text ?? '')
const sort = ref(saved.sort ?? '-id')
const limit = ref(PAGE_SIZES.includes(saved.limit) ? saved.limit : 50)
const offset = ref(0)
const total = ref(0)
const warnings = ref([])
const info = computed(() => pageInfo(offset.value, limit.value, total.value))
const error = ref('')
const showNew = ref(false)
const newError = ref('')

// Queues: saved queries in the sidebar. ?queue=ID shows one instead of the
// plain list; ?new_queue=<query> opens the editor with that query (from the
// search page's "Save as queue").
const queues = ref([])
const queueId = computed(() => (route.query.queue ? Number(route.query.queue) : null))
const queue = computed(() => queues.value.find((q) => q.id === queueId.value) ?? null)
const editing = ref(null) // null, 'new' or the queue being edited
const newQuery = ref('')

async function loadQueues() {
  queues.value = await api.queues().catch(() => queues.value)
}

// The server pages, sorts and filters: only the page shown is loaded.
let seq = 0
async function load() {
  const mine = ++seq
  const paging = { sort: queueId.value ? queueSort.value : sort.value, limit: limit.value, offset: offset.value }
  try {
    let r
    if (queueId.value) {
      r = await api.queueTickets(queueId.value, paging)
    } else {
      const params = { ...paging }
      if (status.value) params.status = status.value
      if (priority.value) params.priority = priority.value
      if (topLevelOnly.value) params.parent = 'none'
      if (text.value.trim()) params.q = text.value.trim()
      r = await api.tickets(params)
    }
    if (mine !== seq) return // a newer load started meanwhile
    tickets.value = r.tickets
    total.value = r.total
    warnings.value = r.warnings
    error.value = ''
    // The list shrank under us (e.g. tickets resolved): show the last page.
    if (!r.tickets.length && r.total && offset.value) offset.value = offsetOf(info.value.pages, limit.value, r.total)
  } catch (e) {
    if (mine !== seq) return
    tickets.value = []
    total.value = 0
    error.value = queueId.value && e.status === 404 ? 'This queue no longer exists, or isn’t shared with you.' : e.message
  }
}
// Queues have their own sort (newest change first), not saved.
const queueSort = ref('-updated')
const sortKey = computed(() => (queueId.value ? queueSort.value : sort.value))
function sortBy(key) {
  if (queueId.value) queueSort.value = toggleSort(queueSort.value, key)
  else sort.value = toggleSort(sort.value, key)
}
function goTo(page) {
  offset.value = offsetOf(page, limit.value, total.value)
}
// Typing in the filter box reloads once the typing stops.
const typed = ref(text.value)
let typing = null
watch(typed, (v) => {
  clearTimeout(typing)
  typing = setTimeout(() => (text.value = v), 300)
})
// A new filter, sort or page size starts at the first page.
watch([status, priority, topLevelOnly, text, sort, queueSort, limit, queueId], () => {
  if (offset.value) offset.value = 0
  else load()
})
watch(offset, load)
watch(queueId, () => (queueSort.value = '-updated'))
onMounted(load)
onMounted(loadQueues)
watch(
  () => route.query.new_queue,
  (q) => {
    if (q === undefined) return
    newQuery.value = String(q)
    editing.value = 'new'
    router.replace({ query: { ...route.query, new_queue: undefined } })
  },
  { immediate: true },
)

function onSaved(q) {
  editing.value = null
  loadQueues()
  router.push({ query: { queue: q.id } })
}
function onDeleted() {
  editing.value = null
  loadQueues()
  router.push({ query: {} })
}
function startNew() {
  newQuery.value = ''
  editing.value = 'new'
}

// Reload when tickets change anywhere (another user, a webhook, a health check).
let stopLive = null
onMounted(() => (stopLive = onTicketsChanged(() => {
  load()
  loadQueues()
})))
onUnmounted(() => stopLive?.())
watch([status, priority, topLevelOnly, text, sort, limit], () => {
  setPref(FILTERS_KEY, {
    status: status.value,
    priority: priority.value,
    topLevelOnly: topLevelOnly.value,
    text: text.value,
    sort: sort.value,
    limit: limit.value,
  }).catch(() => {})
})

async function create(fields) {
  newError.value = ''
  try {
    const t = await api.createTicket(fields)
    showNew.value = false
    router.push(`/tickets/${t.id}`)
  } catch (e) {
    newError.value = e.message
  }
}
</script>

<template>
  <div class="row between">
    <h1>Tickets</h1>
    <button @click="showNew = true">New ticket</button>
  </div>

  <Modal v-model:open="showNew" title="New ticket">
    <TicketForm :error="newError" @submit="create" />
  </Modal>

  <Modal :open="!!editing" :title="editing === 'new' ? 'New queue' : 'Edit queue'" @update:open="(v) => !v && (editing = null)">
    <QueueEditor v-if="editing" :key="editing === 'new' ? 'new' : editing.id" :queue="editing === 'new' ? null : editing"
                 :query="newQuery" @saved="onSaved" @deleted="onDeleted" />
  </Modal>

  <div class="ticket-layout">
  <nav class="side" aria-label="Queues">
    <RouterLink to="/tickets" :class="{ 'router-link-active': !queueId }" active-class="" exact-active-class="">All tickets</RouterLink>
    <div class="side-section">Queues</div>
    <RouterLink v-for="q in queues" :key="q.id" :to="{ query: { queue: q.id } }" :class="{ 'router-link-active': q.id === queueId }" active-class="" exact-active-class=""
                :title="q.query">
      {{ q.name }}<span class="count">{{ q.count }}</span>
    </RouterLink>
    <div class="side-actions"><button type="button" class="link small" @click="startNew">+ New queue</button></div>
  </nav>
  <div class="stack">
  <div v-if="queue" class="queue-head">
    <h2>{{ queue.name }}</h2>
    <span class="mono muted small">{{ queue.query }}</span>
    <span v-if="!queue.can_edit && queue.owner" class="muted small">· shared by {{ queue.owner }}</span>
    <button v-if="queue.can_edit" type="button" class="link small" @click="editing = queue">Edit</button>
  </div>
  <p v-for="w in warnings" :key="w" class="error small">{{ w }}</p>
  <div v-if="!queueId" class="row filters">
    <select v-model="status">
      <option value="">All statuses</option>
      <option v-for="s in STATUSES" :key="s" :value="s">{{ statusLabel(s) }}</option>
    </select>
    <select v-model="priority" aria-label="Priority">
      <option value="">All priorities</option>
      <option value="1">P1</option>
      <option value="2">P2</option>
      <option value="3">P3</option>
      <option value="4">P4</option>
      <option value="1,2">P1 and P2</option>
    </select>
    <input v-model="typed" type="search" class="grow" aria-label="Filter"
           placeholder='Filter, e.g. group:"Service Desk" assigned:me Berlin' />
    <label class="inline"><input type="checkbox" v-model="topLevelOnly" /> Top-level only</label>
  </div>

  <p v-if="error" class="error">{{ error }}</p>
  <div class="table-wrap">
  <table class="tickets">
    <thead>
      <tr>
        <th v-for="c in [['id', 'ID'], ['title', 'Short description'], ['priority', 'Priority'], ['status', 'Status']]" :key="c[0]"
            :aria-sort="sortMark(sortKey, c[0]) === '▲' ? 'ascending' : sortMark(sortKey, c[0]) ? 'descending' : 'none'">
          <button type="button" class="link sort" @click="sortBy(c[0])">{{ c[1] }} {{ sortMark(sortKey, c[0]) }}</button>
        </th>
        <th>Contacts</th><th>Group</th><th>Assignee</th>
        <th :aria-sort="sortMark(sortKey, 'updated') === '▲' ? 'ascending' : sortMark(sortKey, 'updated') ? 'descending' : 'none'">
          <button type="button" class="link sort" @click="sortBy('updated')">Last updated by {{ sortMark(sortKey, 'updated') }}</button>
        </th>
        <th :aria-sort="sortMark(sortKey, 'due') === '▲' ? 'ascending' : sortMark(sortKey, 'due') ? 'descending' : 'none'">
          <button type="button" class="link sort" @click="sortBy('due')">Due {{ sortMark(sortKey, 'due') }}</button>
        </th>
        <th>Children</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="t in tickets" :key="t.id">
        <td><RouterLink :to="`/tickets/${t.id}`" class="mono">{{ t.id }}</RouterLink></td>
        <td>{{ t.title }}</td>
        <td><span :class="['badge', 'prio', `p${t.priority}`]">{{ priorityLabel(t.priority) }}</span></td>
        <td><span :class="['badge', t.status]">{{ statusLabel(t.status) }}</span></td>
        <td>{{ t.contacts.map((c) => c.name).join(', ') || '—' }}</td>
        <td>{{ t.assignment_group || '—' }}</td>
        <td>{{ t.assignee || '—' }}</td>
        <td :title="t.updated_at">{{ t.updated_by || '—' }} <span class="muted small">{{ ago(t.updated_at) }}</span></td>
        <td class="nowrap" :title="t.due_at ? new Date(t.due_at).toLocaleString() : ''">
          <template v-if="t.due_at && ['on_track', 'due_soon', 'overdue'].includes(t.sla)">
            <span :class="['badge', `sla-${t.sla}`]">{{ SLA_LABELS[t.sla] }}</span>
            <span class="muted small"> {{ relative(t.due_at) }}</span>
          </template>
          <span v-else-if="t.sla" :class="['muted', 'small', `sla-${t.sla}`]">{{ SLA_LABELS[t.sla] }}</span>
          <span v-else class="muted">—</span>
        </td>
        <td>{{ t.child_count || '' }}</td>
      </tr>
      <tr v-if="!tickets.length"><td colspan="10" class="muted">{{ queueId ? 'No tickets in this queue.' : 'No tickets yet.' }}</td></tr>
    </tbody>
  </table>
  </div>
  <div class="row pager">
    <span class="muted small">{{ total ? `${info.from.toLocaleString()}–${info.to.toLocaleString()} of ${total.toLocaleString()}` : '' }}</span>
    <span class="grow"></span>
    <button type="button" :disabled="info.page <= 1" @click="goTo(1)" aria-label="First page">«</button>
    <button type="button" :disabled="info.page <= 1" @click="goTo(info.page - 1)">Previous</button>
    <span class="small">Page {{ info.page }} of {{ info.pages }}</span>
    <button type="button" :disabled="info.page >= info.pages" @click="goTo(info.page + 1)">Next</button>
    <button type="button" :disabled="info.page >= info.pages" @click="goTo(info.pages)" aria-label="Last page">»</button>
    <select v-model.number="limit" aria-label="Tickets per page">
      <option v-for="n in PAGE_SIZES" :key="n" :value="n">{{ n }} per page</option>
    </select>
  </div>
  </div>
  </div>
</template>
