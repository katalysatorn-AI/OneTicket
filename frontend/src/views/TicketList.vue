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

const router = useRouter()
const route = useRoute()
const tickets = ref([])
// Filters start from the user's saved preference and are saved when changed.
const FILTERS_KEY = 'ticketList.filters'
const saved = getPref(FILTERS_KEY) || {}
const status = ref(saved.status ?? '')
const topLevelOnly = ref(saved.topLevelOnly ?? true)
const error = ref('')
const showNew = ref(false)
const newError = ref('')

// Queues: saved queries in the sidebar. ?queue=ID shows one instead of the
// plain list; ?new_queue=<query> opens the editor with that query (from the
// search page's "Save as queue").
const queues = ref([])
const queueId = computed(() => (route.query.queue ? Number(route.query.queue) : null))
const queue = computed(() => queues.value.find((q) => q.id === queueId.value) ?? null)
const queueWarnings = ref([])
const editing = ref(null) // null, 'new' or the queue being edited
const newQuery = ref('')

async function loadQueues() {
  queues.value = await api.queues().catch(() => queues.value)
}

async function load() {
  if (queueId.value) {
    try {
      const r = await api.queueTickets(queueId.value)
      tickets.value = r.tickets
      queueWarnings.value = r.warnings
      error.value = ''
    } catch (e) {
      tickets.value = []
      error.value = e.status === 404 ? 'This queue no longer exists, or isn’t shared with you.' : e.message
    }
    return
  }
  const params = {}
  if (status.value) params.status = status.value
  if (topLevelOnly.value) params.parent = 'none'
  try {
    tickets.value = await api.tickets(params)
    error.value = ''
  } catch (e) {
    error.value = e.message
  }
}
watch([status, topLevelOnly, queueId], load, { immediate: true })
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
watch([status, topLevelOnly], () => {
  setPref(FILTERS_KEY, { status: status.value, topLevelOnly: topLevelOnly.value }).catch(() => {})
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
  <p v-for="w in queue ? queueWarnings : []" :key="w" class="error small">{{ w }}</p>
  <div v-if="!queueId" class="row filters">
    <select v-model="status">
      <option value="">All statuses</option>
      <option v-for="s in STATUSES" :key="s" :value="s">{{ statusLabel(s) }}</option>
    </select>
    <label class="inline"><input type="checkbox" v-model="topLevelOnly" /> Top-level only</label>
  </div>

  <p v-if="error" class="error">{{ error }}</p>
  <table class="tickets">
    <thead>
      <tr><th>ID</th><th>Short description</th><th>Priority</th><th>Status</th><th>Contacts</th><th>Group</th><th>Assignee</th><th>Children</th></tr>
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
        <td>{{ t.child_count || '' }}</td>
      </tr>
      <tr v-if="!tickets.length"><td colspan="8" class="muted">{{ queueId ? 'No tickets in this queue.' : 'No tickets yet.' }}</td></tr>
    </tbody>
  </table>
  </div>
  </div>
</template>
