<script setup>
import { ref, watch, onMounted, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import { api, STATUSES, statusLabel } from '../api'
import { getPref, setPref } from '../prefs'
import { onTicketsChanged } from '../live'
import Modal from '../components/Modal.vue'
import TicketForm from '../components/TicketForm.vue'

const router = useRouter()
const tickets = ref([])
// Filters start from the user's saved preference and are saved when changed.
const FILTERS_KEY = 'ticketList.filters'
const saved = getPref(FILTERS_KEY) || {}
const status = ref(saved.status ?? '')
const topLevelOnly = ref(saved.topLevelOnly ?? true)
const error = ref('')
const showNew = ref(false)
const newError = ref('')

async function load() {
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
watch([status, topLevelOnly], load, { immediate: true })

// Reload when tickets change anywhere (another user, a webhook, a health check).
let stopLive = null
onMounted(() => (stopLive = onTicketsChanged(load)))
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

  <div class="row filters">
    <select v-model="status">
      <option value="">All statuses</option>
      <option v-for="s in STATUSES" :key="s" :value="s">{{ statusLabel(s) }}</option>
    </select>
    <label class="inline"><input type="checkbox" v-model="topLevelOnly" /> Top-level only</label>
  </div>

  <p v-if="error" class="error">{{ error }}</p>
  <table class="tickets">
    <thead>
      <tr><th>ID</th><th>Short description</th><th>Status</th><th>Contacts</th><th>Group</th><th>Assignee</th><th>Children</th></tr>
    </thead>
    <tbody>
      <tr v-for="t in tickets" :key="t.id">
        <td><RouterLink :to="`/tickets/${t.id}`" class="mono">{{ t.id }}</RouterLink></td>
        <td>{{ t.title }}</td>
        <td><span :class="['badge', t.status]">{{ statusLabel(t.status) }}</span></td>
        <td>{{ t.contacts.map((c) => c.name).join(', ') || '—' }}</td>
        <td>{{ t.assignment_group || '—' }}</td>
        <td>{{ t.assignee || '—' }}</td>
        <td>{{ t.child_count || '' }}</td>
      </tr>
      <tr v-if="!tickets.length"><td colspan="7" class="muted">No tickets yet.</td></tr>
    </tbody>
  </table>
</template>
