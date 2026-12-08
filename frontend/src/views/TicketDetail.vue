<script setup>
import { ref, computed, watch, nextTick, onMounted, onUnmounted, defineAsyncComponent } from 'vue'
import { useRoute } from 'vue-router'
import { readTicketNotifications } from '../notifications'
import { api, SETTABLE_STATUSES, statusLabel } from '../api'
import { session } from '../session'
import { fill, insert } from '../canned'
import KbPicker from '../components/KbPicker.vue'
import ContactsPicker from '../components/ContactsPicker.vue'
import CisPicker from '../components/CisPicker.vue'
import CiTaskCard from '../components/CiTaskCard.vue'
import HistoryChange from '../components/HistoryChange.vue'
import { timeline } from '../history'
import { IMPACTS, DEGRADATIONS, PRIORITIES, priorityLabel, lookup } from '../priority'
import Modal from '../components/Modal.vue'
import AttachmentList from '../components/AttachmentList.vue'
import { tooBig } from '../attachments'
import { SLA_LABELS, RESPONSE_LABELS, relative, toLocalInput, fromLocalInput, slaRows } from '../sla'
import TicketForm from '../components/TicketForm.vue'
// CodeMirror is large, so the editor loads only when a page shows it.
const MarkdownEditor = defineAsyncComponent(() => import('../components/MarkdownEditor.vue'))
import { renderMarkdown } from '../markdown'
import { onTicketsChanged } from '../live'
import { usePresence, describe } from '../presence'
import { assignChanged, mergeById } from '../merge'

const props = defineProps({ id: String })
const route = useRoute()
const ticket = ref(null)
// Closed tickets are read-only: the server refuses changes, and the page
// shows them without editing controls.
const closed = computed(() => ticket.value?.status === 'closed')
// "2026-12-12T09:30:00Z" -> a local date and time.
const when = (iso) => (iso ? new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : '')
const users = ref([])
const error = ref('')

// Short and long description are edited together and saved with one button.
// `base` is the server text the boxes were last filled from; edits are
// measured against it, so changes made elsewhere never count as yours.
const title = ref('')
const description = ref('')
const base = ref({ title: '', description: '' })
const saved = ref('')
const dirty = computed(() => title.value !== base.value.title || description.value !== base.value.description)
// True while focus is anywhere in the text form (someone may be about to type).
const textFocused = ref(false)
// Someone else changed the text while this user has unsaved edits. (Server
// text equal to what's in the boxes, e.g. just after saving, doesn't count.)
const changedElsewhere = computed(() => {
  const t = ticket.value
  if (!t || !dirty.value) return false
  const moved = t.title !== base.value.title || t.description !== base.value.description
  const matches = t.title === title.value && t.description === description.value
  return moved && !matches
})

// Fill the boxes from the ticket, unless the user is editing them (or
// `force`, after their own save or when they discard their edits).
function syncText(force = false) {
  if (!ticket.value || (!force && (dirty.value || textFocused.value))) return
  title.value = ticket.value.title
  description.value = ticket.value.description
  base.value = { title: ticket.value.title, description: ticket.value.description }
}

function onTextFocusOut(e) {
  textFocused.value = e.currentTarget.contains(e.relatedTarget)
  // Catch up on changes held back while the boxes had focus.
  if (!textFocused.value) syncText()
}

// Loads the ticket. A different ticket replaces the page; the same ticket
// is merged in place, so only what changed re-renders.
// The contact's satisfaction survey (backend satisfaction.rs), or null.
const survey = ref(null)
async function load() {
  const id = props.id
  try {
    const t = await api.ticket(id)
    if (id !== props.id) return // navigated away meanwhile
    error.value = ''
    if (ticket.value?.id === t.id) {
      assignChanged(ticket.value, t)
      syncText()
    } else {
      ticket.value = t
      syncText(true)
    }
    // Seeing the ticket reads its notifications.
    readTicketNotifications(t.id)
    // Only resolved and closed tickets can have a satisfaction survey.
    survey.value = ['resolved', 'closed'].includes(t.status) ? await api.ticketSatisfaction(t.id).catch(() => null) : null
  } catch (e) {
    if (id === props.id) error.value = e.status === 404 ? `${props.id} not found` : e.message
  }
}
onMounted(async () => (users.value = await api.users().catch(() => [])))

// --- Assignment group and assignee ---
const groups = ref([])
const members = ref(null) // ids of the ticket's group's members; null without a group
onMounted(async () => (groups.value = await api.groups().catch(() => [])))
// Assignment groups, plus the ticket's own group if it has stopped being one.
const groupOptions = computed(() =>
  groups.value.filter((g) => g.is_assignment || g.id === ticket.value?.assignment_group_id),
)
watch(
  () => ticket.value?.assignment_group_id,
  async (gid) => {
    if (!gid) return (members.value = null)
    const g = await api.group(gid).catch(() => null)
    if (gid === ticket.value?.assignment_group_id) members.value = g ? g.members.map((m) => m.id) : null
  },
)
// Active users, limited to the group's members when there is a group; the
// current assignee always stays listed.
const assigneeOptions = computed(() =>
  users.value.filter(
    (u) =>
      u.id === ticket.value?.assignee_id ||
      (u.is_active && (!members.value || members.value.includes(u.id))),
  ),
)

// The due date: shown, or being changed.
const dueEdit = ref(null)
async function saveDue(value) {
  if (await patch({ due_at: value })) dueEdit.value = null
}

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
  if (await patch({ title: title.value, description: description.value })) {
    syncText(true)
    saved.value = 'Saved.'
  }
}

// --- Priority: mode and matrix from Settings. ---
const prioSettings = ref(null)
api.priority().then((s) => (prioSettings.value = s)).catch(() => {})
const prioMode = computed(() => prioSettings.value?.mode ?? 'suggested')
// What the matrix says for this ticket (shown when someone picked another).
const matrixPriority = computed(() => ticket.value && lookup(prioSettings.value?.matrix, ticket.value.impact, ticket.value.degradation))

// --- Notes ---
const notes = ref([])

// --- History: the notes and every other change to the ticket. "Show
// changes" (on unless unticked, remembered in this browser) can hide all
// but the notes. ---
const showChanges = ref(localStorage.getItem('oneticket.showChanges') !== '0')
const changes = ref(null)
async function loadChanges() {
  if (!showChanges.value || !ticket.value) return
  changes.value = await api.ticketHistory(ticket.value.id).catch(() => changes.value)
}
watch(showChanges, (on) => {
  localStorage.setItem('oneticket.showChanges', on ? '1' : '0')
  loadChanges()
})
// Any change to the ticket (here or elsewhere) moves updated_at.
watch(() => [ticket.value?.id, ticket.value?.updated_at], loadChanges)
// A public note's email being sent or failing doesn't, but its note's status does.
watch(() => notes.value.map((n) => n.email_status).join(), loadChanges)
const historyRows = computed(() => timeline(notes.value, showChanges.value ? changes.value : null))
const noteBody = ref('')
const notePublic = ref(false)
const noteError = ref('')
const posting = ref(false)
let pollTimer

async function loadNotes({ fresh = false } = {}) {
  clearTimeout(pollTimer)
  const id = props.id
  const next = await api.notes(id).catch(() => null)
  if (fresh) loadWatchers()
  if (fresh) loadFiles()
  if (id !== props.id || !next) return
  // Merge so existing notes keep their DOM; only new or changed ones render.
  if (fresh) notes.value = next
  else mergeById(notes.value, next)
  // Public notes are emailed in the background; check back until they settle.
  if (notes.value.some((n) => n.email_status === 'pending')) pollTimer = setTimeout(loadNotes, 2000)
  if (fresh) scrollToNote()
}

// A link to a note (e.g. from search) is /tickets/TICK00001#note-12.
async function scrollToNote() {
  if (!route.hash.startsWith('#note-')) return
  await nextTick()
  document.getElementById(route.hash.slice(1))?.scrollIntoView({ block: 'center' })
}
watch(() => route.hash, scrollToNote)
onUnmounted(() => clearTimeout(pollTimer))

// --- Watching: get this ticket's notifications ---
const watchers = ref([])
const watching = computed(() => watchers.value.some((w) => w.id === session.user?.id))
async function loadWatchers() {
  const id = props.id
  const next = await api.watchers(id).catch(() => null)
  if (id === props.id && next) watchers.value = next
}
async function toggleWatch() {
  watchers.value = await (watching.value ? api.unwatch(props.id) : api.watch(props.id))
}

// --- Attachments: the ticket's own files, and files on notes ---
const files = ref([])
const noteFiles = ref([])
const fileError = ref('')
const uploading = ref(false)
const maxMb = ref(25)
const ticketFiles = computed(() => files.value.filter((f) => !f.note_id))
const filesOf = (noteId) => files.value.filter((f) => f.note_id === noteId)
async function loadFiles() {
  const id = props.id
  const next = await api.attachments(id).catch(() => null)
  if (id === props.id && next) files.value = next
}
api.ticketSettings().then((s) => (maxMb.value = s.attachment_max_mb ?? 25)).catch(() => {})
async function upload(list, noteId) {
  const big = tooBig(list, maxMb.value)
  if (big.length) throw new Error(`Files can be at most ${maxMb.value} MB: ${big.join(', ')}`)
  for (const f of list) await api.uploadAttachment(props.id, f, noteId)
}
async function addFiles(e) {
  fileError.value = ''
  uploading.value = true
  try {
    await upload(e.target.files)
  } catch (err) {
    fileError.value = err.message
  } finally {
    uploading.value = false
    e.target.value = ''
    await loadFiles()
  }
}

// --- Canned responses, inserted into the note with placeholders filled ---
const canned = ref(null) // loaded the first time the menu opens
async function loadCanned() {
  if (!canned.value) canned.value = await api.cannedResponses().catch(() => [])
}
function useCanned(e) {
  const c = canned.value?.find((x) => String(x.id) === e.target.value)
  e.target.value = ''
  if (c) noteBody.value = insert(noteBody.value, fill(c.body, ticket.value, session.user))
}

// --- Contact access: email a contact a single-use link to the ticket ---
const linkBusy = ref(false)
const linkMessage = ref('')
const linkFailed = ref(false)
async function sendLink(c) {
  if (!confirm(`Email ${c.name} <${c.email}> a link to see this ticket and reply?`)) return
  linkBusy.value = true
  linkMessage.value = ''
  try {
    const r = await api.sendContactLink(props.id, c.id)
    linkFailed.value = false
    linkMessage.value = `Sent to ${r.to}.`
    loadNotes()
  } catch (e) {
    linkFailed.value = true
    linkMessage.value = e.message
  } finally {
    linkBusy.value = false
  }
}

async function addNote() {
  const uploaded = []
  noteError.value = ''
  posting.value = true
  try {
    const big = tooBig(noteFiles.value, maxMb.value)
    if (big.length) throw new Error(`Files can be at most ${maxMb.value} MB: ${big.join(', ')}`)
    // Files go up first and the note claims them, so a public note's email
    // carries them. If the note fails, they're removed again.
    for (const f of noteFiles.value) uploaded.push(await api.uploadAttachment(props.id, f))
    await api.addNote(props.id, { body: noteBody.value, is_public: notePublic.value, attachment_ids: uploaded.map((a) => a.id) })
    uploaded.length = 0
    noteBody.value = ''
    notePublic.value = false
    noteFiles.value = []
    await loadNotes()
    await loadFiles()
  } catch (e) {
    noteError.value = e.message
    for (const a of uploaded) await api.deleteAttachment(a.id).catch(() => {})
  } finally {
    posting.value = false
  }
}

// Who a public note goes to. With the service portal's address set, each
// contact with an email address gets their own email with an access link;
// otherwise they get one shared email.
const portalUrl = ref(null)
api.portalInfo().then((i) => (portalUrl.value = i.url)).catch(() => {})
const emailed = computed(() => ticket.value?.contacts.filter((c) => c.email) ?? [])
const notEmailed = computed(() => ticket.value?.contacts.filter((c) => !c.email) ?? [])

const EMAIL_LABELS = { pending: 'Sending email…', sent: 'Emailed', failed: 'Email failed', skipped: 'Not emailed' }

// --- Child and parent tickets ---
const tab = ref('children')
const newRelated = ref(null) // 'child' | 'parent' while its modal is open
const relatedError = ref('')
// Nearest first: the direct parent, then its parent, and so on.
const parents = computed(() => [...(ticket.value?.ancestors ?? [])].reverse())

function openNew(kind) {
  relatedError.value = ''
  newRelated.value = kind
}

async function createRelated(fields) {
  relatedError.value = ''
  try {
    if (newRelated.value === 'child') {
      await api.createTicket({ ...fields, parent_id: props.id })
      tab.value = 'children'
    } else {
      await api.createParent(props.id, fields)
      tab.value = 'parents'
    }
    newRelated.value = null
    await load()
  } catch (e) {
    relatedError.value = e.message
  }
}

watch(() => props.id, () => {
  textFocused.value = false
  load()
  loadNotes({ fresh: true })
}, { immediate: true })

// Who else is on this ticket. Typing in the description (while it has focus,
// so live syncs don't count) or in the note box marks this page as writing.
const { others, writing } = usePresence(computed(() => props.id))
watch([title, description], () => {
  if (textFocused.value) writing('description')
})
watch(noteBody, (v) => {
  if (v) writing('note')
})
const othersWriting = (field) =>
  others.value.filter((v) => v.activity === 'writing' && v.field === field).map((v) => v.name)

// Live updates: someone else (or a webhook, a health check) changed tickets.
const stopLive = onTicketsChanged(() => {
  load()
  loadNotes()
})
onUnmounted(stopLive)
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
      <p v-if="others.length" class="presence" aria-live="polite">
        <span v-for="v in others" :key="v.user_id" :class="['presence-item', v.activity]">{{ describe(v) }}</span>
      </p>
      <div class="row between">
        <h1 class="mono ticket-id">{{ ticket.id }}</h1>
        <div class="row">
          <span v-if="closed" :class="['badge', 'closed']">Closed</span>
          <label v-else class="inline">Status
            <select :value="ticket.status" @change="patch({ status: $event.target.value })">
              <option v-for="s in SETTABLE_STATUSES" :key="s" :value="s">{{ statusLabel(s) }}</option>
            </select>
          </label>
          <label class="inline">Group
            <select :disabled="closed" :value="ticket.assignment_group_id ?? ''" @change="patch({ assignment_group_id: $event.target.value ? Number($event.target.value) : null })">
              <option value="">None</option>
              <option v-for="g in groupOptions" :key="g.id" :value="g.id">{{ g.name }}</option>
            </select>
          </label>
          <label class="inline">Assignee
            <select :disabled="closed" :value="ticket.assignee_id ?? ''" @change="patch({ assignee_id: $event.target.value ? Number($event.target.value) : null })">
              <option value="">Unassigned</option>
              <option v-for="u in assigneeOptions" :key="u.id" :value="u.id">{{ u.display_name || u.username }}</option>
            </select>
          </label>
        </div>
      </div>
      <div class="row ticket-priority">
        <label class="inline">Users affected
          <select :disabled="closed" :value="ticket.impact" @change="patch({ impact: $event.target.value })">
            <option v-for="i in IMPACTS" :key="i.value" :value="i.value">{{ i.label }}</option>
          </select>
        </label>
        <label class="inline">Degradation
          <select :disabled="closed" :value="ticket.degradation" @change="patch({ degradation: $event.target.value })">
            <option v-for="d in DEGRADATIONS" :key="d.value" :value="d.value">{{ d.label }}</option>
          </select>
        </label>
        <label v-if="prioMode === 'suggested' && !closed" class="inline">Priority
          <select :class="['prio', `p${ticket.priority}`]" :value="ticket.priority" @change="patch({ priority: Number($event.target.value) })">
            <option v-for="p in PRIORITIES" :key="p" :value="p">{{ priorityLabel(p) }}</option>
          </select>
          <span v-if="matrixPriority && matrixPriority !== ticket.priority" class="hint">
            set by hand; the matrix says {{ priorityLabel(matrixPriority) }}
          </span>
        </label>
        <span v-else class="inline">Priority
          <span :class="['badge', 'prio', `p${ticket.priority}`]">{{ priorityLabel(ticket.priority) }}</span>
          <span v-if="prioMode === 'automatic'" class="hint">from the matrix</span>
        </span>
      </div>
      <div v-if="ticket.due_at || ticket.respond_by" class="row sla-row small">
        <template v-if="dueEdit === null">
          <span v-if="ticket.due_at">Due {{ when(ticket.due_at) }}
            <span v-if="ticket.sla" :class="['badge', `sla-${ticket.sla}`]">{{ SLA_LABELS[ticket.sla] }}</span>
            <span v-if="['on_track', 'due_soon', 'overdue'].includes(ticket.sla)" class="muted">{{ relative(ticket.due_at) }}</span>
            <span class="hint">{{ ticket.due_by_hand ? 'set by hand' : `from the ${priorityLabel(ticket.priority)} target` }}</span>
          </span>
          <span v-if="ticket.response_sla" class="muted" :title="ticket.respond_by ? `Respond by ${when(ticket.respond_by)}` : ''">
            · {{ RESPONSE_LABELS[ticket.response_sla] }}<template v-if="ticket.response_sla === 'pending'"> by {{ when(ticket.respond_by) }}</template>
          </span>
          <template v-if="!closed">
            <button type="button" class="link small" @click="dueEdit = toLocalInput(ticket.due_at)">Change due date</button>
            <button v-if="ticket.due_by_hand" type="button" class="link small" @click="saveDue(null)">Use the target</button>
          </template>
        </template>
        <form v-else class="row" @submit.prevent="saveDue(fromLocalInput(dueEdit))">
          <label class="inline">Due <input v-model="dueEdit" type="datetime-local" required /></label>
          <button>Save</button>
          <button type="button" class="link" @click="dueEdit = null">Cancel</button>
        </form>
      </div>
      <p v-if="closed" class="notice small closed-notice">
        Closed {{ when(ticket.closed_at) }}. Closed tickets can't be changed; if the problem comes back, open a new ticket.
      </p>
      <p v-else-if="ticket.status === 'resolved' && ticket.closes_at" class="muted small">
        Resolved {{ when(ticket.resolved_at) }}. It closes by itself on {{ when(ticket.closes_at) }} unless it's reopened.
      </p>
      <div v-if="survey" class="notice small survey-answer">
        <template v-if="survey.rating != null">
          <strong>Satisfaction: {{ '★'.repeat(survey.rating) }}{{ '☆'.repeat(5 - survey.rating) }} {{ survey.rating }}/5</strong>
          from {{ survey.contact ?? 'the contact' }}, {{ when(survey.answered_at) }}
          <p v-if="survey.comment" class="survey-comment">{{ survey.comment }}</p>
        </template>
        <template v-else>
          Satisfaction survey sent to {{ survey.contact ?? 'the contact' }} {{ when(survey.sent_at) }}; no answer yet (open until {{ when(survey.expires_at) }}).
        </template>
      </div>
      <template v-if="closed">
        <h2 class="ticket-title">{{ ticket.title }}</h2>
        <div v-if="ticket.description.trim()" class="markdown" v-html="renderMarkdown(ticket.description)" />
        <p v-else class="muted">No long description.</p>
        <div class="field">
          <span>Contacts (affected users / callers)</span>
          <span>{{ ticket.contacts.map((c) => c.email ? `${c.name} <${c.email}>` : c.name).join(', ') || '—' }}</span>
        </div>
        <div class="field">
          <span>Configuration Items</span>
          <span v-if="ticket.cis.length"><template v-for="(c, i) in ticket.cis" :key="c.id">{{ i ? ', ' : '' }}<RouterLink :to="`/cis/${c.id}`" class="mono">{{ c.id }}</RouterLink> {{ c.name }}</template></span>
          <span v-else>—</span>
        </div>
      </template>
      <form v-else class="stack" @submit.prevent="saveText" @focusin="textFocused = true" @focusout="onTextFocusOut">
        <label>Short description <input v-model="title" required maxlength="200" /></label>
        <div class="field"><span>Long description</span>
          <MarkdownEditor v-model="description" :ticket-id="ticket.id" :rows="6" placeholder="Details, steps to reproduce, impact…" />
          <p v-if="othersWriting('description').length" class="hint presence-hint">{{ othersWriting('description').join(', ') }} {{ othersWriting('description').length === 1 ? 'is' : 'are' }} editing the description too. Saving may overwrite their changes, or theirs yours.</p>
        </div>
        <div class="row">
          <button :disabled="!dirty">Save</button>
          <button v-if="dirty" type="button" class="link" @click="syncText(true)">Discard changes</button>
          <span v-if="saved && !dirty" class="ok small">{{ saved }}</span>
        </div>
        <p v-if="changedElsewhere" class="notice small">
          Someone else changed the short or long description while you were editing. Saving replaces their version with yours.
          <button type="button" class="link" @click="syncText(true)">Load their version</button> (discards your edits)
        </p>
      </form>
      <div v-if="!closed" class="field">
        <span>Contacts (affected users / callers)</span>
        <ContactsPicker :model-value="ticket.contacts" @update:model-value="patch({ contact_ids: $event.map((c) => c.id) })" />
        <div v-if="ticket.contacts.some((c) => c.email)" class="row small contact-links">
          <span class="muted">Send an access link (to see the ticket and reply, once, for 7 days):</span>
          <button v-for="c in ticket.contacts.filter((c) => c.email)" :key="c.id" type="button" class="link small"
                  :disabled="linkBusy" @click="sendLink(c)">{{ c.name }}</button>
        </div>
        <p v-if="linkMessage" class="small" :class="{ error: linkFailed }" role="status">{{ linkMessage }}</p>
      </div>
      <div v-if="!closed" class="field">
        <span>Configuration Items (what the ticket is about)</span>
        <CisPicker :model-value="ticket.cis" @update:model-value="patch({ ci_ids: $event.map((c) => c.id) })" />
      </div>
      <p class="muted small">Opened by {{ ticket.created_by || 'a deleted user' }} · {{ ticket.created_at }} · updated {{ ticket.updated_at }}</p>
      <div class="row small watch-row">
        <button type="button" class="secondary small" :aria-pressed="watching" @click="toggleWatch">{{ watching ? '★ Watching' : '☆ Watch' }}</button>
        <span v-if="watchers.length" class="muted" :title="watchers.map((w) => w.name).join(', ')">
          {{ watchers.length }} watching: {{ watchers.map((w) => w.name).slice(0, 3).join(', ') }}<template v-if="watchers.length > 3"> and {{ watchers.length - 3 }} more</template>
        </span>
        <span v-else class="hint">Watch to get this ticket's notifications.</span>
      </div>
    </div>

    <CiTaskCard :ticket-id="ticket.id" :updated-at="ticket.updated_at" @done="load(); loadNotes()" />

    <div class="card stack">
      <div class="row between card-head">
        <h2 class="card-title">History</h2>
        <label class="inline small"><input v-model="showChanges" type="checkbox" /> Show changes</label>
      </div>
      <form v-if="!closed" class="stack" @submit.prevent="addNote">
        <MarkdownEditor v-model="noteBody" :ticket-id="ticket.id" :rows="4" :mention-users="users" placeholder="Add a note… (type @ to notify someone)" />
        <p v-if="othersWriting('note').length" class="hint presence-hint">{{ othersWriting('note').join(', ') }} {{ othersWriting('note').length === 1 ? 'is' : 'are' }} also writing a note.</p>
        <div class="row between">
          <label class="inline">
            <input type="checkbox" v-model="notePublic" /> Public note
            <span class="hint">
              <template v-if="!ticket.contacts.length">(no contact on this ticket, so it won't be emailed)</template>
              <template v-else-if="!emailed.length">(no contact has an email address, so it won't be emailed)</template>
              <template v-else>({{ portalUrl ? 'an email with an access link to each of' : 'one email to' }} {{ emailed.map((c) => `${c.name} <${c.email}>`).join(', ') }}<template v-if="notEmailed.length">; not {{ notEmailed.map((c) => c.name).join(', ') }}, who {{ notEmailed.length === 1 ? 'has' : 'have' }} no email address</template>)</template>
            </span>
          </label>
          <button :disabled="posting || !noteBody.trim()">{{ notePublic ? 'Add and email' : 'Add note' }}</button>
        </div>
        <label class="inline small">📎 Attach files
          <input type="file" multiple @change="(e) => (noteFiles = [...e.target.files])" />
        </label>
        <label class="inline small">Insert response
          <select class="canned-select" @focus="loadCanned" @pointerdown="loadCanned" @change="useCanned">
            <option value="">Choose…</option>
            <option v-for="c in canned ?? []" :key="c.id" :value="c.id">{{ c.name }}{{ c.shared ? '' : ' (mine)' }}</option>
            <option v-if="canned && !canned.length" disabled>None yet: add them in Settings</option>
          </select>
        </label>
        <KbPicker :portal-url="portalUrl" @insert="(t) => (noteBody = insert(noteBody, t))" />
        <p v-if="noteError" class="error small">{{ noteError }}</p>
      </form>
      <ul class="notes">
        <template v-for="r in historyRows" :key="r.key">
        <li v-if="r.kind === 'change'" class="change-row"><HistoryChange :e="r.item" /></li>
        <li v-else :id="`note-${r.item.id}`" :class="{ public: r.item.is_public, target: route.hash === `#note-${r.item.id}` }">
          <div class="row small entry-head">
            <strong>{{ r.item.author || 'Deleted user' }}</strong>
            <span class="muted">{{ r.item.created_at }}</span>
            <span :class="['badge', r.item.is_public ? 'public' : 'internal']">{{ r.item.is_public ? 'Public' : 'Internal' }}</span>
            <span v-if="r.item.email_status" :class="['email-status', r.item.email_status]">
              {{ EMAIL_LABELS[r.item.email_status] }}<template v-if="r.item.email_to && r.item.email_status !== 'skipped'"> to {{ r.item.email_to }}</template><template v-if="r.item.email_error">: {{ r.item.email_error }}</template>
            </span>
          </div>
          <div class="markdown note-body" v-html="renderMarkdown(r.item.body)" />
          <AttachmentList :files="filesOf(r.item.id)" :closed="closed" @removed="loadFiles" />
        </li>
        </template>
        <li v-if="!historyRows.length" class="muted">No notes yet.</li>
      </ul>
    </div>

    <div class="card stack">
      <div class="row between card-head">
        <h2 class="card-title">Attachments <span class="count">{{ files.length }}</span></h2>
        <label v-if="!closed" class="button small file-button">{{ uploading ? 'Uploading…' : 'Add files' }}
          <input type="file" multiple hidden :disabled="uploading" @change="addFiles" />
        </label>
      </div>
      <AttachmentList :files="ticketFiles" :closed="closed" @removed="loadFiles" />
      <p v-if="!files.length" class="muted small">No files. Up to {{ maxMb }} MB each.</p>
      <p v-else-if="files.length > ticketFiles.length" class="muted small">Files added with notes are shown under their note.</p>
      <p v-if="fileError" class="error small">{{ fileError }}</p>
    </div>

    <div v-if="slaRows(ticket).length" class="card stack">
      <h2 class="card-title">SLAs</h2>
      <div class="table-wrap">
        <table class="sla-table">
          <thead><tr><th>SLA</th><th>Target</th><th>Due</th><th>Met at</th><th>Margin</th><th>State</th></tr></thead>
          <tbody>
            <tr v-for="r in slaRows(ticket)" :key="r.name">
              <td>{{ r.name }}</td>
              <td>{{ r.target }}</td>
              <td :title="r.due">{{ when(r.due) }}</td>
              <td>{{ r.at ? when(r.at) : '—' }}</td>
              <td>{{ r.margin }}</td>
              <td>
                <span v-if="r.state" :class="['badge', `sla-${r.state}`]">{{ (r.name === 'Response' ? RESPONSE_LABELS : SLA_LABELS)[r.state] }}</span>
                <span v-else class="muted">—</span>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>

    <div class="card stack related">
      <div class="tabs card-head" role="tablist">
        <button type="button" role="tab" :aria-selected="tab === 'children'" :class="{ active: tab === 'children' }" @click="tab = 'children'">
          Child tickets <span class="count">{{ ticket.children.length }}</span>
        </button>
        <button type="button" role="tab" :aria-selected="tab === 'parents'" :class="{ active: tab === 'parents' }" @click="tab = 'parents'">
          Parent tickets <span class="count">{{ parents.length }}</span>
        </button>
      </div>

      <template v-if="tab === 'children'">
        <div class="rules">
          <label class="inline">
            <input type="checkbox" :disabled="closed" :checked="ticket.resolve_children"
                   @change="patch({ resolve_children: $event.target.checked })" />
            When this ticket is resolved, resolve its child tickets
          </label>
          <label class="inline">
            <input type="checkbox" :disabled="closed" :checked="ticket.resolve_when_children_done"
                   @change="patch({ resolve_when_children_done: $event.target.checked })" />
            When all child tickets are resolved or closed, resolve this ticket
          </label>
        </div>
        <ul class="children">
          <li v-for="c in ticket.children" :key="c.id">
            <RouterLink :to="`/tickets/${c.id}`" class="mono">{{ c.id }}</RouterLink>
            {{ c.title }}
            <span :class="['badge', 'prio', `p${c.priority}`]">{{ priorityLabel(c.priority) }}</span>
            <span :class="['badge', c.status]">{{ statusLabel(c.status) }}</span>
            <span v-if="c.child_count" class="muted small">+{{ c.child_count }}</span>
          </li>
          <li v-if="!ticket.children.length" class="muted">No child tickets.</li>
        </ul>
        <div v-if="!closed"><button type="button" @click="openNew('child')">Open new child ticket</button></div>
      </template>

      <template v-else>
        <ul class="children">
          <li v-for="(p, i) in parents" :key="p.id">
            <RouterLink :to="`/tickets/${p.id}`" class="mono">{{ p.id }}</RouterLink>
            {{ p.title }}
            <span :class="['badge', 'prio', `p${p.priority}`]">{{ priorityLabel(p.priority) }}</span>
            <span :class="['badge', p.status]">{{ statusLabel(p.status) }}</span>
            <span class="muted small">{{ i === 0 ? 'direct parent' : `${i + 1} levels up` }}</span>
          </li>
          <li v-if="!parents.length" class="muted">This is a top-level ticket.</li>
        </ul>
        <p v-if="parents.length && (parents[0].resolve_children || parents[0].resolve_when_children_done)" class="muted small rules">
          <template v-if="parents[0].resolve_children">Resolving {{ parents[0].id }} also resolves this ticket. </template>
          <template v-if="parents[0].resolve_when_children_done">{{ parents[0].id }} is resolved once all its child tickets, including this one, are resolved or closed.</template>
        </p>
        <div v-if="!closed && parents[0]?.status !== 'closed'"><button type="button" @click="openNew('parent')">Open new parent ticket</button></div>
      </template>
    </div>

    <Modal :open="!!newRelated" @update:open="(v) => { if (!v) newRelated = null }"
           :title="newRelated === 'parent' ? `New parent of ${ticket.id}` : `New child of ${ticket.id}`">
      <p v-if="newRelated === 'parent' && parents.length" class="muted small" style="margin:0">
        {{ ticket.id }} is currently under {{ parents[0].id }}. The new ticket goes between them:
        {{ parents[0].id }} › new ticket › {{ ticket.id }}.
      </p>
      <TicketForm :contacts="ticket.contacts" :cis="ticket.cis.filter((c) => c.status !== 'retired')" :error="relatedError"
                  :submit-label="newRelated === 'parent' ? 'Create parent' : 'Create child'"
                  @submit="createRelated" />
    </Modal>
  </template>
</template>
