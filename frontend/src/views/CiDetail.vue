<script setup>
import { ref, computed, watch, onMounted, defineAsyncComponent } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, statusLabel } from '../api'
import { session } from '../session'
import { renderMarkdown } from '../markdown'
import CiPicker from '../components/CiPicker.vue'
import ContactPicker from '../components/ContactPicker.vue'
import HistoryChange from '../components/HistoryChange.vue'
import { timeline } from '../history'
// CodeMirror is large, so the editor loads only when the form shows.
const MarkdownEditor = defineAsyncComponent(() => import('../components/MarkdownEditor.vue'))

// One CI: view, edit, or create (id "new", optionally ?parent=CI00001).
const props = defineProps({ id: String })
const route = useRoute()
const router = useRouter()

const STATUSES = ['active', 'maintenance', 'retired']
const ci = ref(null)
const kinds = ref([])
const groups = ref([])
const editing = ref(false)
const form = ref(null)
const error = ref('')

const isNew = computed(() => props.id === 'new')

onMounted(async () => {
  ;[kinds.value, groups.value] = await Promise.all([api.ciKinds().catch(() => []), api.groups().catch(() => [])])
})

function formFrom(c) {
  return {
    name: c?.name ?? '',
    kind_id: c?.kind_id ?? '',
    status: c?.status ?? 'active',
    parent: c?.parent ?? null,
    owner_group_id: c?.owner_group_id ?? '',
    contact: c?.contact ?? null,
    description: c?.description ?? '',
    attributes: (c?.attributes ?? []).map((a) => ({ ...a })),
  }
}

async function load() {
  error.value = ''
  editing.value = false
  if (isNew.value) {
    ci.value = null
    let parent = null
    if (route.query.parent) {
      const p = await api.ci(route.query.parent).catch(() => null)
      if (p) parent = { id: p.id, name: p.name }
    }
    form.value = formFrom({ parent })
    if (!form.value.attributes.length) form.value.attributes.push({ key: '', value: '' })
    editing.value = true
    return
  }
  try {
    ci.value = await api.ci(props.id)
  } catch (e) {
    error.value = e.status === 404 ? `${props.id} doesn't exist.` : e.message
  }
}
watch(() => [props.id, route.query.parent], load, { immediate: true })

function startEdit() {
  const parent = ci.value.ancestors.at(-1)
  form.value = formFrom({ ...ci.value, parent: parent ? { id: parent.id, name: parent.name } : null })
  form.value.attributes.push({ key: '', value: '' })
  editing.value = true
}

function cancel() {
  if (isNew.value) router.push('/cis')
  else editing.value = false
}

async function save() {
  error.value = ''
  const f = form.value
  const body = {
    name: f.name,
    kind_id: f.kind_id || null,
    status: f.status,
    parent_id: f.parent?.id || null,
    owner_group_id: f.owner_group_id || null,
    contact_id: f.contact?.id || null,
    description: f.description,
    attributes: f.attributes,
  }
  try {
    const saved = isNew.value ? await api.createCi(body) : await api.updateCi(props.id, body)
    if (isNew.value) router.push(`/cis/${saved.id}`)
    else {
      ci.value = saved
      editing.value = false
    }
  } catch (e) {
    error.value = e.message
  }
}

const note = ref('')

// --- History: the notes and every other change to the CI. "Show changes"
// (on unless unticked, shared with tickets, remembered in this browser) can
// hide all but the notes. The old "Status changed" log lines are left out:
// status changes are in the changes. ---
const showChanges = ref(localStorage.getItem('oneticket.showChanges') !== '0')
const changes = ref(null)
async function loadChanges() {
  if (!showChanges.value || !ci.value?.id) return
  changes.value = await api.ciHistory(ci.value.id).catch(() => changes.value)
}
watch(showChanges, (on) => {
  localStorage.setItem('oneticket.showChanges', on ? '1' : '0')
  loadChanges()
})
// The CI is reloaded after every save, note and reactivation.
watch(ci, loadChanges)
const historyRows = computed(() =>
  timeline((ci.value?.notes || []).filter((n) => !n.is_system), showChanges.value ? changes.value : null),
)
async function addNote() {
  error.value = ''
  try {
    ci.value = await api.addCiNote(ci.value.id, note.value)
    note.value = ''
  } catch (e) {
    error.value = e.message
  }
}

async function reactivate() {
  if (!confirm(`Reactivate ${ci.value.id}? It goes back to active and can be edited and linked again.`)) return
  error.value = ''
  try {
    ci.value = await api.reactivateCi(ci.value.id)
  } catch (e) {
    error.value = e.message
  }
}

async function remove() {
  const kids = ci.value.children.length
  const moved = kids ? ` Its ${kids} child Configuration Item(s) will move up to ${ci.value.parent_id || 'the top level'}.` : ''
  if (!confirm(`Delete ${ci.value.id} ${ci.value.name}?${moved}`)) return
  try {
    await api.deleteCi(ci.value.id)
    router.push('/cis')
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <nav class="crumbs">
    <RouterLink to="/cis">Configuration Items</RouterLink>
    <template v-for="a in ci?.ancestors ?? []" :key="a.id">
      › <RouterLink :to="`/cis/${a.id}`">{{ a.id }}</RouterLink>
    </template>
    › <span class="mono">{{ isNew ? 'New Configuration Item' : props.id }}</span>
  </nav>
  <p v-if="error && !editing" class="error">{{ error }}</p>

  <form v-if="editing && form" class="card stack" @submit.prevent="save">
    <h2>{{ isNew ? 'New Configuration Item' : `Edit ${props.id}` }}</h2>
    <label>Name <input v-model="form.name" required maxlength="200" /></label>
    <div class="grid2">
      <label>Kind
        <select v-model="form.kind_id">
          <option value="">None</option>
          <option v-for="k in kinds" :key="k.id" :value="k.id">{{ k.name }}</option>
        </select>
      </label>
      <label>Status
        <select v-model="form.status">
          <option v-for="s in isNew ? STATUSES.filter((x) => x !== 'retired') : STATUSES" :key="s" :value="s">{{ s }}</option>
        </select>
        <span v-if="form.status === 'maintenance' && ci?.status !== 'maintenance'" class="hint">
          health checks will log outages here instead of opening tickets
        </span>
        <span v-if="form.status === 'retired' && ci?.status !== 'retired'" class="hint">
          A retired Configuration Item is read-only and can't be linked to tickets. Retire it once the work on it is done.
        </span>
      </label>
      <label>Owner group
        <select v-model="form.owner_group_id">
          <option value="">None</option>
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
        <span class="hint">Its members can edit this Configuration Item.<template v-if="!session.user?.is_admin"> Pick a group you are in.</template></span>
      </label>
      <div class="field"><span>Contact</span><ContactPicker v-model="form.contact" /></div>
    </div>
    <div class="field"><span>Parent Configuration Item</span><CiPicker v-model="form.parent" :exclude="isNew ? '' : props.id" hide-retired /></div>
    <div class="field"><span>Description</span><MarkdownEditor v-model="form.description" :rows="4" /></div>
    <div class="field">
      <span>Details <span class="hint">e.g. IP address, serial number, location</span></span>
      <div v-for="(a, i) in form.attributes" :key="i" class="row">
        <input v-model="a.key" placeholder="Name" maxlength="64" class="attr-key" />
        <input v-model="a.value" placeholder="Value" maxlength="1000" />
        <button type="button" class="link danger-text" @click="form.attributes.splice(i, 1)">Remove</button>
      </div>
      <div><button type="button" class="link" @click="form.attributes.push({ key: '', value: '' })">+ Add detail</button></div>
    </div>
    <p v-if="error" class="error small">{{ error }}</p>
    <div class="row">
      <button>{{ isNew ? 'Create' : 'Save' }}</button>
      <button type="button" class="link" @click="cancel">Cancel</button>
    </div>
  </form>

  <template v-else-if="ci">
    <div class="card stack">
      <div class="section-title">
        <h1><span class="mono">{{ ci.id }}</span> {{ ci.name }}</h1>
        <div class="row">
          <button v-if="ci.can_edit" @click="startEdit">Edit</button>
          <button v-if="ci.status === 'retired' && session.user?.is_admin" @click="reactivate">Reactivate</button>
          <button v-if="session.user?.is_admin" class="danger" @click="remove">Delete</button>
        </div>
      </div>
      <dl class="facts">
        <dt>Kind</dt><dd>{{ ci.kind || '—' }}</dd>
        <dt>Status</dt><dd><span class="badge" :class="`ci-${ci.status}`">{{ ci.status }}</span></dd>
        <dt>Owner group</dt><dd>{{ ci.owner_group || '—' }}</dd>
        <dt>Contact</dt>
        <dd>{{ ci.contact ? ci.contact.name : '—' }}<span v-if="ci.contact?.email" class="muted"> &lt;{{ ci.contact.email }}&gt;</span></dd>
        <template v-for="a in ci.attributes" :key="a.key"><dt>{{ a.key }}</dt><dd>{{ a.value || '—' }}</dd></template>
      </dl>
      <div v-if="ci.description.trim()" class="markdown" v-html="renderMarkdown(ci.description)" />
      <p v-if="ci.status === 'retired'" class="notice">This Configuration Item is retired, so it is read-only.</p>
      <p v-else-if="ci.status === 'maintenance'" class="notice">
        In maintenance: outages from its health checks are logged in its notes, and no tickets are opened or reopened.
      </p>
      <p v-else-if="!ci.can_edit" class="muted small">Only members of the owner group and admins can edit this Configuration Item.</p>
    </div>

    <div class="card stack">
      <div class="section-title">
        <h2>Children</h2>
        <RouterLink v-if="ci.can_edit" :to="{ path: '/cis/new', query: { parent: ci.id } }" class="button">Add child Configuration Item</RouterLink>
      </div>
      <ul v-if="ci.children.length" class="children">
        <li v-for="c in ci.children" :key="c.id">
          <RouterLink :to="`/cis/${c.id}`" class="mono">{{ c.id }}</RouterLink>
          <span>{{ c.name }}</span>
          <span class="muted small">{{ c.kind }}</span>
          <span class="badge" :class="`ci-${c.status}`">{{ c.status }}</span>
        </li>
      </ul>
      <p v-else class="muted">No child Configuration Items.</p>
    </div>

    <div class="card stack">
      <h2>Tickets</h2>
      <ul v-if="ci.tickets.length" class="children">
        <li v-for="t in ci.tickets" :key="t.id">
          <RouterLink :to="`/tickets/${t.id}`" class="mono">{{ t.id }}</RouterLink>
          <span>{{ t.title }}</span>
          <span class="badge" :class="t.status">{{ statusLabel(t.status) }}</span>
        </li>
      </ul>
      <p v-else class="muted">No tickets are about this Configuration Item.</p>
      <p v-if="ci.status !== 'retired'" class="muted small">A Configuration Item can't be retired while open tickets are about it.</p>
    </div>

    <div v-if="ci.checks.length" class="card stack">
      <h2>Health checks</h2>
      <ul class="children">
        <li v-for="(c, i) in ci.checks" :key="i">
          <span class="badge" :class="`monitor-${c.state}`">{{ c.state }}</span>
          <span>{{ c.name }}</span>
          <span class="muted small">{{ c.kind === 'monitor' ? 'URL check' : `via ${c.source}` }}</span>
        </li>
      </ul>
      <p class="muted small">When one of these goes down, its ticket gets this Configuration Item.</p>
    </div>

    <div class="card stack">
      <div class="row between">
        <h2>History</h2>
        <label class="inline small"><input v-model="showChanges" type="checkbox" /> Show changes</label>
      </div>
      <p class="muted small">Notes and every change to this Configuration Item, newest first. Notes are internal and never emailed.</p>
      <form v-if="ci.status !== 'retired'" class="stack" @submit.prevent="addNote">
        <textarea v-model="note" rows="3" placeholder="Add a note (markdown)…" required />
        <div><button>Add note</button></div>
      </form>
      <ul v-if="historyRows.length" class="notes">
        <template v-for="r in historyRows" :key="r.key">
          <li v-if="r.kind === 'change'" class="change-row"><HistoryChange :e="r.item" of="ci" /></li>
          <li v-else>
            <div class="muted small">{{ r.item.author || 'deleted user' }} · {{ new Date(r.item.created_at).toLocaleString() }}</div>
            <div class="markdown note-body" v-html="renderMarkdown(r.item.body)" />
          </li>
        </template>
      </ul>
      <p v-else class="muted">No notes yet.</p>
    </div>
  </template>
</template>
