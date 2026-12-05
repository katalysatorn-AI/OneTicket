<script setup>
import { ref, computed, watch, onMounted } from 'vue'
import { api, STATUSES, statusLabel } from '../api'
import SearchBox from './SearchBox.vue'
import { emptyBuilder, toQuery, fromQuery } from '../queueQuery'

// Creates or edits a queue: a name, a query (built with simple fields or
// written in search syntax) and who it's shared with. Shows how many tickets
// the query matches as you go. Emits saved(queue) and deleted().
const props = defineProps({
  queue: { type: Object, default: null }, // null: a new queue
  query: { type: String, default: '' }, // starting query for a new queue
})
const emit = defineEmits(['saved', 'deleted'])

const name = ref(props.queue?.name ?? '')
const start = props.queue?.query ?? props.query
const parsed = start ? fromQuery(start) : emptyBuilder()
// Simple fields when the query fits them; search syntax otherwise.
const mode = ref(parsed ? 'simple' : 'syntax')
const builder = ref(parsed ?? emptyBuilder())
const text = ref(start || toQuery(builder.value))

const userIds = ref((props.queue?.shared_users ?? []).map((u) => u.id))
const groupIds = ref((props.queue?.shared_groups ?? []).map((g) => g.id))
const users = ref([])
const groups = ref([])
onMounted(async () => {
  ;[users.value, groups.value] = await Promise.all([api.users().catch(() => []), api.groups().catch(() => [])])
})
const userName = (u) => u.display_name || u.username
const assignmentGroups = computed(() => groups.value.filter((g) => g.is_assignment || g.name === builder.value.group))
const shareableUsers = computed(() => users.value.filter((u) => u.is_active && u.id !== (props.queue?.owner_id ?? null)))

// The query being edited, whichever way.
const query = computed(() => (mode.value === 'simple' ? toQuery(builder.value) : text.value.trim()))

function switchMode(to) {
  if (to === mode.value) return
  if (to === 'syntax') {
    text.value = toQuery(builder.value)
  } else {
    const b = fromQuery(text.value)
    if (!b) {
      error.value = 'This query uses more than the simple fields can show. Edit it in search syntax, or clear it first.'
      return
    }
    builder.value = b
  }
  error.value = ''
  mode.value = to
}

// Live preview: how many tickets match, and any problems with the query.
const preview = ref(null)
let timer
watch(
  query,
  (q) => {
    clearTimeout(timer)
    if (!q) return (preview.value = null)
    timer = setTimeout(async () => {
      const r = await api.previewQueue(q).catch(() => null)
      if (q === query.value) preview.value = r
    }, 300)
  },
  { immediate: true },
)

const error = ref('')
const saving = ref(false)
async function save() {
  error.value = ''
  saving.value = true
  const body = { name: name.value, query: query.value, user_ids: userIds.value, group_ids: groupIds.value }
  try {
    const saved = props.queue ? await api.updateQueue(props.queue.id, body) : await api.createQueue(body)
    emit('saved', saved)
  } catch (e) {
    error.value = e.message
  } finally {
    saving.value = false
  }
}

async function remove() {
  if (!confirm(`Delete the queue “${props.queue.name}”? People it's shared with lose it too.`)) return
  try {
    await api.deleteQueue(props.queue.id)
    emit('deleted')
  } catch (e) {
    error.value = e.message
  }
}

// Share lists by name ('users' or 'groups'): refs passed from the template
// would arrive unwrapped.
const shares = { users: userIds, groups: groupIds }
function addShare(kind, id) {
  const list = shares[kind]
  if (id && !list.value.includes(Number(id))) list.value = [...list.value, Number(id)]
}
const dropShare = (kind, id) => (shares[kind].value = shares[kind].value.filter((x) => x !== id))
</script>

<template>
  <form class="stack queue-editor" @submit.prevent="save">
    <label>Name <input v-model="name" required maxlength="100" placeholder="e.g. Service desk – unassigned" /></label>

    <div class="field">
      <div class="row between">
        <span>Tickets in this queue</span>
        <div class="segmented" role="tablist">
          <button type="button" role="tab" :aria-selected="mode === 'simple'" :class="{ on: mode === 'simple' }" @click="switchMode('simple')">Simple</button>
          <button type="button" role="tab" :aria-selected="mode === 'syntax'" :class="{ on: mode === 'syntax' }" @click="switchMode('syntax')">Search syntax</button>
        </div>
      </div>

      <div v-if="mode === 'simple'" class="builder">
        <label>Status
          <select v-model="builder.status">
            <option value="">Any</option>
            <option value="open">Open (not resolved or closed)</option>
            <option value="done">Done (resolved or closed)</option>
            <option v-for="s in STATUSES" :key="s" :value="s">{{ statusLabel(s) }}</option>
          </select>
        </label>
        <label>Group
          <select v-model="builder.group">
            <option value="">Any</option>
            <option value="none">No group</option>
            <option v-for="g in assignmentGroups" :key="g.id" :value="g.name">{{ g.name }}</option>
          </select>
        </label>
        <label>Assignee
          <select v-model="builder.assignee">
            <option value="">Anyone</option>
            <option value="me">Me (whoever is looking)</option>
            <option value="none">Unassigned</option>
            <option v-for="u in users.filter((u) => u.is_active || u.username === builder.assignee)" :key="u.id" :value="u.username">{{ userName(u) }}</option>
          </select>
        </label>
        <label>Contact <input v-model.trim="builder.contact" placeholder="Name or email" /></label>
        <label>Words <input v-model="builder.words" placeholder="In the title or description" /></label>
        <label class="inline"><input type="checkbox" v-model="builder.topLevel" /> Top-level tickets only</label>
      </div>
      <template v-else>
        <SearchBox v-model="text" placeholder='e.g. is:open group:"Service desk" assigned:none' />
        <span class="hint">Any search filter works: <span class="mono">is:</span>, <span class="mono">status:</span>, <span class="mono">group:</span>, <span class="mono">assigned:</span>, <span class="mono">contact:</span>, <span class="mono">parent:none</span>, <span class="mono">after:7d</span>, words… <span class="mono">me</span> means whoever is looking.</span>
      </template>

      <p class="hint query-preview">
        <span v-if="mode === 'simple'" class="mono">{{ query || '—' }} · </span>
        <template v-if="preview">{{ preview.tickets.length }} {{ preview.tickets.length === 1 ? 'ticket matches' : 'tickets match' }} now</template>
      </p>
      <p v-for="w in preview?.warnings ?? []" :key="w" class="error small">{{ w }}</p>
    </div>

    <div class="field">
      <span>Share with</span>
      <ul v-if="userIds.length || groupIds.length" class="chips">
        <li v-for="id in groupIds" :key="`g${id}`" class="chip">
          <span>{{ groups.find((g) => g.id === id)?.name ?? '…' }} <span class="muted">(group)</span></span>
          <button type="button" class="link" :aria-label="`Stop sharing with ${groups.find((g) => g.id === id)?.name}`" @click="dropShare('groups', id)">×</button>
        </li>
        <li v-for="id in userIds" :key="`u${id}`" class="chip">
          <span>{{ userName(users.find((u) => u.id === id) ?? { username: '…' }) }}</span>
          <button type="button" class="link" :aria-label="`Stop sharing with ${userName(users.find((u) => u.id === id) ?? { username: '' })}`" @click="dropShare('users', id)">×</button>
        </li>
      </ul>
      <p v-else class="hint">Only you see it.</p>
      <div class="row">
        <select aria-label="Share with a group" @change="addShare('groups', $event.target.value); $event.target.value = ''">
          <option value="">Add a group…</option>
          <option v-for="g in groups.filter((g) => !groupIds.includes(g.id))" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
        <select aria-label="Share with a person" @change="addShare('users', $event.target.value); $event.target.value = ''">
          <option value="">Add a person…</option>
          <option v-for="u in shareableUsers.filter((u) => !userIds.includes(u.id))" :key="u.id" :value="u.id">{{ userName(u) }}</option>
        </select>
      </div>
    </div>

    <p v-if="error" class="error small">{{ error }}</p>
    <div class="row between">
      <button :disabled="saving || !query || !name.trim()">{{ queue ? 'Save queue' : 'Create queue' }}</button>
      <button v-if="queue" type="button" class="link danger-text" @click="remove">Delete queue</button>
    </div>
  </form>
</template>
