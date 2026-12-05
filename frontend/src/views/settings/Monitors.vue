<script setup>
import { ref, onMounted, onUnmounted } from 'vue'
import { api } from '../../api'
import Modal from '../../components/Modal.vue'
import CiPicker from '../../components/CiPicker.vue'
import WebhookChecks from '../../components/WebhookChecks.vue'

const monitors = ref([])
const error = ref('')
const showNew = ref(false)
const blank = () => ({ urls: '', interval_secs: 60, timeout_secs: 10, expected_status: '', failure_threshold: 3 })
const form = ref(blank())
const addError = ref('')
const checking = ref(new Set())

const editing = ref(null)
const editOpen = ref(false)
const editError = ref('')

// Re-read the list now and then so status and last check stay current.
const load = async () => {
  try {
    monitors.value = await api.monitors()
    error.value = ''
  } catch (e) {
    error.value = e.message
  }
}
let timer
onMounted(() => {
  load()
  timer = setInterval(load, 10000)
})
onUnmounted(() => clearInterval(timer))

const settings = (f) => ({
  interval_secs: Number(f.interval_secs),
  timeout_secs: Number(f.timeout_secs),
  expected_status: f.expected_status === '' || f.expected_status === null ? null : Number(f.expected_status),
  failure_threshold: Number(f.failure_threshold),
})

async function add() {
  addError.value = ''
  const urls = form.value.urls.split(/\s+/).filter(Boolean)
  try {
    await api.createMonitors({ urls, ...settings(form.value) })
    form.value = blank()
    showNew.value = false
    load()
  } catch (e) {
    addError.value = e.message
  }
}

async function checkNow(m) {
  checking.value.add(m.id)
  try {
    const updated = await api.checkMonitor(m.id)
    monitors.value = monitors.value.map((x) => (x.id === m.id ? updated : x))
  } catch (e) {
    error.value = e.message
  } finally {
    checking.value.delete(m.id)
  }
}

function edit(m) {
  editError.value = ''
  editing.value = { ...m, expected_status: m.expected_status ?? '', ciPick: m.ci ? { id: m.ci, name: m.ci_name } : null }
  editOpen.value = true
}

async function save() {
  editError.value = ''
  const f = editing.value
  try {
    await api.updateMonitor(f.id, { name: f.name, url: f.url, enabled: f.enabled, ci_id: f.ciPick?.id ?? null, ...settings(f) })
    editOpen.value = false
    load()
  } catch (e) {
    editError.value = e.message
  }
}

async function remove() {
  const f = editing.value
  const note = f.ticket ? ` Its ticket ${f.ticket} stays open.` : ''
  if (!confirm(`Stop checking ${f.url}?${note}`)) return
  try {
    await api.deleteMonitor(f.id)
    editOpen.value = false
    load()
  } catch (e) {
    editError.value = e.message
  }
}

const stateLabel = (m) => (!m.enabled ? 'paused' : m.state)

const lastResult = (m) => {
  if (!m.last_checked_at) return '—'
  if (m.last_error) return m.last_error
  return `HTTP ${m.last_status_code} in ${m.last_response_ms} ms`
}

function ago(iso) {
  if (!iso) return 'never'
  const s = Math.max(0, Math.round((Date.now() - new Date(iso)) / 1000))
  if (s < 60) return `${s} s ago`
  if (s < 3600) return `${Math.round(s / 60)} min ago`
  if (s < 86400) return `${Math.round(s / 3600)} h ago`
  return new Date(iso).toLocaleString()
}

const every = (secs) => (secs % 60 === 0 ? `${secs / 60} min` : `${secs} s`)
</script>

<template>
  <div class="row between">
    <h2>URL checks</h2>
    <button @click="showNew = !showNew">{{ showNew ? 'Cancel' : 'Add URLs' }}</button>
  </div>
  <p class="muted small">
    OneTicket requests each URL on a schedule. When one fails several checks in a row, a ticket is opened
    for it, and the ticket is resolved again as soon as the URL responds normally.
  </p>

  <form v-if="showNew" class="card stack" @submit.prevent="add">
    <label>URLs <span class="hint">One per line. Each becomes its own check with the settings below.</span>
      <textarea v-model="form.urls" rows="4" placeholder="https://example.com/health&#10;https://intranet.example.com" required></textarea>
    </label>
    <div class="grid2">
      <label>Check every (seconds) <input v-model="form.interval_secs" type="number" min="10" max="86400" required /></label>
      <label>Timeout (seconds) <input v-model="form.timeout_secs" type="number" min="1" max="60" required /></label>
      <label>Expected status <input v-model="form.expected_status" type="number" min="100" max="599" placeholder="Any 2xx" /></label>
      <label>Failures before down <input v-model="form.failure_threshold" type="number" min="1" max="100" required /></label>
    </div>
    <div class="row"><button>Add</button><span v-if="addError" class="error">{{ addError }}</span></div>
  </form>

  <p v-if="error" class="error">{{ error }}</p>

  <div v-if="monitors.length" class="table-wrap">
  <table class="tickets">
    <thead><tr><th>Status</th><th>URL</th><th>Last check</th><th>Ticket</th><th></th></tr></thead>
    <tbody>
      <tr v-for="m in monitors" :key="m.id" :class="{ inactive: !m.enabled }">
        <td><span class="badge" :class="`monitor-${stateLabel(m)}`">{{ stateLabel(m) }}</span></td>
        <td>
          <div>{{ m.name }}</div>
          <a :href="m.url" target="_blank" rel="noopener" class="small mono">{{ m.url }}</a>
          <div class="muted small">every {{ every(m.interval_secs) }} · down after {{ m.failure_threshold }} failed</div>
          <div v-if="m.ci" class="small">Configuration Item <RouterLink :to="`/cis/${m.ci}`" class="mono">{{ m.ci }}</RouterLink> {{ m.ci_name }}
            <span v-if="m.ci_maintenance" class="badge maintenance" title="Outages are logged on the CI; no tickets are opened">maintenance</span></div>
        </td>
        <td class="small">
          <div :title="m.last_checked_at || ''">{{ ago(m.last_checked_at) }}</div>
          <div :class="m.last_error ? 'error' : 'muted'">{{ lastResult(m) }}</div>
        </td>
        <td><RouterLink v-if="m.ticket" :to="`/tickets/${m.ticket}`" class="mono">{{ m.ticket }}</RouterLink></td>
        <td class="actions">
          <button class="link" :disabled="checking.has(m.id)" @click="checkNow(m)">
            {{ checking.has(m.id) ? 'Checking…' : 'Check now' }}
          </button>
          <button class="link" @click="edit(m)">Edit</button>
        </td>
      </tr>
    </tbody>
  </table>
  </div>
  <p v-else-if="!showNew" class="muted">No URLs are being checked yet.</p>

  <WebhookChecks />

  <Modal v-model:open="editOpen" title="Edit health check">
    <form v-if="editing" class="stack" @submit.prevent="save">
      <label>Name <input v-model="editing.name" required /></label>
      <label>URL <input v-model="editing.url" type="url" required /></label>
      <div class="grid2">
        <label>Check every (seconds) <input v-model="editing.interval_secs" type="number" min="10" max="86400" required /></label>
        <label>Timeout (seconds) <input v-model="editing.timeout_secs" type="number" min="1" max="60" required /></label>
        <label>Expected status <input v-model="editing.expected_status" type="number" min="100" max="599" placeholder="Any 2xx" /></label>
        <label>Failures before down <input v-model="editing.failure_threshold" type="number" min="1" max="100" required /></label>
      </div>
      <div class="field">
        <span>Configuration Item <span class="hint">what this URL is; its outage tickets get this Configuration Item</span></span>
        <CiPicker v-model="editing.ciPick" hide-retired allow-create :create-name="editing.name" />
      </div>
      <label class="inline"><input type="checkbox" v-model="editing.enabled" /> Check this URL</label>
      <div class="row between">
        <div class="row"><button>Save</button><span v-if="editError" class="error">{{ editError }}</span></div>
        <button type="button" class="danger" @click="remove">Delete</button>
      </div>
    </form>
  </Modal>
</template>
