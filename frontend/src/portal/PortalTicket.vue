<script setup>
import { ref, computed, watch } from 'vue'
import { useRoute } from 'vue-router'
import { portalApi } from './api'
import { STATUS_LABELS } from './forms'
import { renderMarkdown } from '../markdown'
import { fileSize } from '../attachments'

const props = defineProps({ id: { type: String, required: true } })
const route = useRoute()
const ticket = ref(null)
const error = ref('')
const body = ref('')
const busy = ref(false)
const files = ref([])
const when = (iso) => (iso ? new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : '')
const closed = computed(() => ticket.value?.status === 'closed')

watch(
  () => props.id,
  async (id) => {
    try {
      ticket.value = await portalApi.ticket(id)
    } catch (e) {
      error.value = e.status === 404 ? "This ticket doesn't exist, or isn't yours." : e.message
    }
  },
  { immediate: true },
)

async function send() {
  busy.value = true
  error.value = ''
  try {
    const ids = []
    for (const f of files.value) ids.push((await portalApi.uploadFile(props.id, f)).id)
    ticket.value = await portalApi.reply(props.id, body.value, ids)
    body.value = ''
    files.value = []
  } catch (e) {
    error.value = e.message
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="stack portal-form">
    <RouterLink to="/tickets" class="small">← My tickets</RouterLink>
    <p v-if="route.query.raised && ticket" class="notice">Thanks: your request is raised as <strong class="mono">{{ ticket.id }}</strong>. We'll keep you posted here.</p>
    <p v-if="!ticket && error" class="error">{{ error }}</p>
    <template v-else-if="ticket">
      <div class="card stack">
        <div class="row between">
          <h1 class="card-title"><span class="mono muted">{{ ticket.id }}</span> {{ ticket.title }}</h1>
          <span :class="['badge', ticket.status]">{{ STATUS_LABELS[ticket.status] || ticket.status }}</span>
        </div>
        <p class="muted small">
          <template v-if="ticket.form">{{ ticket.form }} · </template>Raised {{ when(ticket.created_at) }}
          <template v-if="ticket.resolved_at"> · resolved {{ when(ticket.resolved_at) }}</template>
          <template v-else-if="ticket.due_at && !closed"> · expected by {{ when(ticket.due_at) }}</template>
        </p>
        <div v-if="ticket.description.trim()" class="markdown" v-html="renderMarkdown(ticket.description)" />
      </div>
      <div class="card stack">
        <h2 class="card-title">Updates</h2>
        <ul class="notes">
          <li v-for="(n, i) in ticket.notes" :key="i" :class="['public', { mine: n.mine }]">
            <div class="row small entry-head">
              <strong>{{ n.mine ? 'You' : n.author || 'Support' }}</strong>
              <span class="muted">{{ when(n.created_at) }}</span>
            </div>
            <div class="markdown note-body" v-html="renderMarkdown(n.body)" />
            <ul v-if="n.files?.length" class="attachments">
              <li v-for="f in n.files" :key="f.id">
                <a :href="portalApi.fileUrl(ticket.id, f.id)" download>📎 {{ f.filename }}</a>
                <span class="muted small">{{ fileSize(f.size) }}</span>
              </li>
            </ul>
          </li>
          <li v-if="!ticket.notes.length" class="muted">No updates yet.</li>
        </ul>
        <form v-if="!closed" class="stack" @submit.prevent="send">
          <label>Add a reply <textarea v-model="body" rows="3" placeholder="More detail, or an answer to a question" /></label>
          <label class="inline small">📎 Attach files
            <input :key="files.length === 0" type="file" multiple @change="(e) => (files = [...e.target.files])" />
          </label>
          <div class="row">
            <button :disabled="busy || !body.trim()">Send</button>
            <span v-if="error" class="error">{{ error }}</span>
          </div>
        </form>
        <p v-else class="muted small">This ticket is closed. If the problem comes back, raise a new request.</p>
      </div>
    </template>
  </div>
</template>
