<script setup>
import { ref, watch } from 'vue'
import { api, statusLabel } from '../api'

// A ticket's History tab: every change, newest first, with who made it and
// how (a webhook, a URL check, the resolve rules, auto-close...). Reloads
// when the ticket changes (`updated-at`).
const props = defineProps({ ticketId: { type: String, required: true }, updatedAt: { type: String, default: '' } })

const events = ref(null)
const error = ref('')
const open = ref(new Set()) // ids of description changes shown in full

async function load() {
  try {
    events.value = await api.ticketHistory(props.ticketId)
    error.value = ''
  } catch (e) {
    error.value = e.message
  }
}
watch(() => [props.ticketId, props.updatedAt], load, { immediate: true })

const LABELS = {
  title: 'Short description',
  description: 'Description',
  status: 'Status',
  group: 'Assignment group',
  assignee: 'Assignee',
  parent: 'Parent ticket',
  resolve_children: 'Resolve children with this ticket',
  resolve_when_children_done: 'Resolve when all children are done',
}

function who(e) {
  if (e.actor && e.via) return `${e.actor}, via ${e.via}`
  return e.actor || e.via || 'OneTicket'
}

const show = (field, v) => (v == null || v === '' ? '—' : field === 'status' ? statusLabel(v) : v)

function toggle(id) {
  const s = new Set(open.value)
  s.has(id) ? s.delete(id) : s.add(id)
  open.value = s
}
</script>

<template>
  <div class="card stack">
    <h2 class="card-title">History</h2>
    <p v-if="error" class="error small">{{ error }}</p>
    <p v-else-if="events && !events.length" class="muted">No changes recorded.</p>
    <ul v-else-if="events" class="history">
      <li v-for="e in events" :key="e.id">
        <span class="when" :title="e.created_at">{{ new Date(e.created_at).toLocaleString() }}</span>
        <div class="change">
          <span class="muted small">{{ who(e) }}</span>
          <span v-if="e.field === 'created'">Opened the ticket: <strong>{{ e.new_value }}</strong></span>
          <span v-else-if="e.field === 'note'">Added {{ e.new_value === 'public' ? 'a public' : 'an internal' }} note</span>
          <span v-else-if="e.field === 'contact' || e.field === 'ci'">
            {{ e.new_value ? 'Added' : 'Removed' }} {{ e.field === 'ci' ? 'CI' : 'contact' }}
            <strong>{{ e.new_value || e.old_value }}</strong>
          </span>
          <template v-else-if="e.field === 'description'">
            <span>Changed the description <button type="button" class="link small" @click="toggle(e.id)">{{ open.has(e.id) ? 'Hide' : 'Show' }} change</button></span>
            <template v-if="open.has(e.id)">
              <span class="muted small">Before</span><pre class="text">{{ e.old_value || '—' }}</pre>
              <span class="muted small">After</span><pre class="text">{{ e.new_value || '—' }}</pre>
            </template>
          </template>
          <span v-else>
            {{ LABELS[e.field] || e.field }}: <del>{{ show(e.field, e.old_value) }}</del> → <strong>{{ show(e.field, e.new_value) }}</strong>
          </span>
        </div>
      </li>
    </ul>
    <p v-else class="muted">Loading…</p>
  </div>
</template>
