<script setup>
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import { api, STATUSES, statusLabel } from '../api'
import ContactPicker from '../components/ContactPicker.vue'

const props = defineProps({ id: String })
const ticket = ref(null)
const users = ref([])
const error = ref('')

// Short and long description are edited together and saved with one button.
const title = ref('')
const description = ref('')
const saved = ref('')
const dirty = computed(() => ticket.value && (title.value !== ticket.value.title || description.value !== ticket.value.description))

async function load() {
  error.value = ''
  try {
    ticket.value = await api.ticket(props.id)
    title.value = ticket.value.title
    description.value = ticket.value.description
  } catch (e) {
    error.value = e.status === 404 ? `${props.id} not found` : e.message
  }
}
onMounted(async () => (users.value = await api.users().catch(() => [])))

async function patch(fields) {
  error.value = saved.value = ''
  try {
    await api.updateTicket(props.id, fields)
    await load()
    return true
  } catch (e) {
    error.value = e.message
  }
}

async function saveText() {
  if (await patch({ title: title.value, description: description.value })) saved.value = 'Saved.'
}

// --- Notes ---
const notes = ref([])
const noteBody = ref('')
const notePublic = ref(false)
const noteError = ref('')
const posting = ref(false)
let pollTimer

async function loadNotes() {
  clearTimeout(pollTimer)
  notes.value = await api.notes(props.id).catch(() => [])
  // Public notes are emailed in the background; check back until they settle.
  if (notes.value.some((n) => n.email_status === 'pending')) pollTimer = setTimeout(loadNotes, 2000)
}
onUnmounted(() => clearTimeout(pollTimer))

async function addNote() {
  noteError.value = ''
  posting.value = true
  try {
    await api.addNote(props.id, { body: noteBody.value, is_public: notePublic.value })
    noteBody.value = ''
    notePublic.value = false
    await loadNotes()
  } catch (e) {
    noteError.value = e.message
  } finally {
    posting.value = false
  }
}

const EMAIL_LABELS = { pending: 'Sending email…', sent: 'Emailed', failed: 'Email failed', skipped: 'Not emailed' }

const childTitle = ref('')
async function addChild() {
  try {
    await api.createTicket({ title: childTitle.value, parent_id: props.id })
    childTitle.value = ''
    load()
  } catch (e) {
    error.value = e.message
  }
}

watch(() => props.id, () => {
  load()
  loadNotes()
}, { immediate: true })
</script>

<template>
  <p v-if="error" class="error">{{ error }}</p>
  <template v-if="ticket">
    <nav class="crumbs">
      <RouterLink to="/tickets">Tickets</RouterLink>
      <template v-for="a in ticket.ancestors" :key="a.id">
        › <RouterLink :to="`/tickets/${a.id}`">{{ a.id }}</RouterLink>
      </template>
      › <span class="mono">{{ ticket.id }}</span>
    </nav>

    <div class="card stack">
      <div class="row between">
        <h1 class="mono ticket-id">{{ ticket.id }}</h1>
        <div class="row">
          <label class="inline">Status
            <select :value="ticket.status" @change="patch({ status: $event.target.value })">
              <option v-for="s in STATUSES" :key="s" :value="s">{{ statusLabel(s) }}</option>
            </select>
          </label>
          <label class="inline">Assignee
            <select :value="ticket.assignee_id ?? ''" @change="patch({ assignee_id: $event.target.value ? Number($event.target.value) : null })">
              <option value="">Unassigned</option>
              <option v-for="u in users.filter((u) => u.is_active || u.id === ticket.assignee_id)" :key="u.id" :value="u.id">{{ u.display_name || u.username }}</option>
            </select>
          </label>
        </div>
      </div>
      <form class="stack" @submit.prevent="saveText">
        <label>Short description <input v-model="title" required maxlength="200" /></label>
        <label>Long description <textarea v-model="description" rows="6" placeholder="Details, steps to reproduce, impact…" /></label>
        <div class="row">
          <button :disabled="!dirty">Save</button>
          <button v-if="dirty" type="button" class="link" @click="title = ticket.title; description = ticket.description">Discard changes</button>
          <span v-if="saved && !dirty" class="ok small">{{ saved }}</span>
        </div>
      </form>
      <div class="field">
        <span>Contact (affected user / caller)</span>
        <ContactPicker :model-value="ticket.contact" @update:model-value="patch({ contact_id: $event?.id ?? null })" />
      </div>
      <p class="muted small">Opened by {{ ticket.created_by || 'a deleted user' }} · {{ ticket.created_at }} · updated {{ ticket.updated_at }}</p>
    </div>

    <div class="card stack">
      <h2 class="card-title">Notes</h2>
      <ul class="notes">
        <li v-for="n in notes" :key="n.id" :class="{ public: n.is_public }">
          <div class="row small">
            <strong>{{ n.author || 'Deleted user' }}</strong>
            <span class="muted">{{ n.created_at }}</span>
            <span :class="['badge', n.is_public ? 'public' : 'internal']">{{ n.is_public ? 'Public' : 'Internal' }}</span>
            <span v-if="n.email_status" :class="['email-status', n.email_status]">
              {{ EMAIL_LABELS[n.email_status] }}<template v-if="n.email_to && n.email_status !== 'skipped'"> to {{ n.email_to }}</template><template v-if="n.email_error">: {{ n.email_error }}</template>
            </span>
          </div>
          <p class="description">{{ n.body }}</p>
        </li>
        <li v-if="!notes.length" class="muted">No notes yet.</li>
      </ul>
      <form class="stack" @submit.prevent="addNote">
        <textarea v-model="noteBody" rows="4" required placeholder="Add a note…" />
        <div class="row between">
          <label class="inline">
            <input type="checkbox" v-model="notePublic" /> Public note
            <span class="hint">
              <template v-if="!ticket.contact">(no contact on this ticket, so it won't be emailed)</template>
              <template v-else-if="!ticket.contact.email">({{ ticket.contact.name }} has no email address, so it won't be emailed)</template>
              <template v-else>(emails {{ ticket.contact.name }} at {{ ticket.contact.email }})</template>
            </span>
          </label>
          <button :disabled="posting">{{ notePublic ? 'Add and email' : 'Add note' }}</button>
        </div>
        <p v-if="noteError" class="error small">{{ noteError }}</p>
      </form>
    </div>

    <h2>Cascaded tickets</h2>
    <ul class="children">
      <li v-for="c in ticket.children" :key="c.id">
        <RouterLink :to="`/tickets/${c.id}`" class="mono">{{ c.id }}</RouterLink>
        {{ c.title }}
        <span :class="['badge', c.status]">{{ statusLabel(c.status) }}</span>
        <span v-if="c.child_count" class="muted small">+{{ c.child_count }}</span>
      </li>
      <li v-if="!ticket.children.length" class="muted">None yet.</li>
    </ul>
    <form class="row" @submit.prevent="addChild">
      <input v-model="childTitle" placeholder="Cascade a new ticket from this one…" required />
      <button>Add</button>
    </form>
  </template>
</template>
