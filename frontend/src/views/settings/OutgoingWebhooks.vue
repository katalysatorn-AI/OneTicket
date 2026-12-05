<script setup>
// Outgoing webhooks (backend hooks_out.rs): ticket events posted to Slack,
// Discord, ntfy or any URL. URLs and secrets are write-only.
import { ref, onMounted } from 'vue'
import { api } from '../../api'

const EVENTS = [
  ['created', 'Ticket opened'],
  ['assigned', 'Group or assignee changed'],
  ['status', 'Status changed'],
  ['sla_warning', 'Due soon'],
  ['sla_breached', 'Overdue'],
]
const FORMATS = {
  slack: 'Slack (incoming webhook)',
  discord: 'Discord (channel webhook)',
  ntfy: 'ntfy (topic URL)',
  json: 'JSON (any URL)',
}
const URL_HINTS = {
  slack: 'https://hooks.slack.com/services/…',
  discord: 'https://discord.com/api/webhooks/…',
  ntfy: 'https://ntfy.sh/your-topic',
  json: 'https://example.com/oneticket-events',
}

const hooks = ref([])
const groups = ref([])
const editing = ref(null) // the hook being edited (id null: a new one)
const form = ref(null)
const error = ref('')
const results = ref({}) // id -> test result text
const when = (iso) => (iso ? new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : '')

async function load() {
  hooks.value = await api.outgoingWebhooks()
}
onMounted(async () => {
  ;[groups.value] = await Promise.all([api.groups().catch(() => []), load()])
})

function edit(h) {
  error.value = ''
  editing.value = h ?? { id: null, has_secret: false }
  form.value = {
    name: h?.name ?? '',
    enabled: h?.enabled ?? true,
    format: h?.format ?? 'slack',
    url: '',
    secret: '',
    clear_secret: false,
    events: [...(h?.events ?? ['created', 'assigned', 'sla_breached'])],
    group_id: h?.group_id ?? '',
    max_priority: h?.max_priority ?? '',
  }
}

async function save() {
  error.value = ''
  const body = {
    ...form.value,
    group_id: form.value.group_id ? Number(form.value.group_id) : null,
    max_priority: form.value.max_priority ? Number(form.value.max_priority) : null,
  }
  try {
    if (editing.value.id) await api.updateOutgoingWebhook(editing.value.id, body)
    else await api.createOutgoingWebhook(body)
    editing.value = form.value = null
    await load()
  } catch (e) {
    error.value = e.message
  }
}

async function remove(h) {
  if (!confirm(`Delete the webhook "${h.name}"?`)) return
  await api.deleteOutgoingWebhook(h.id)
  await load()
}

async function test(h) {
  results.value = { ...results.value, [h.id]: 'Sending…' }
  try {
    const r = await api.testOutgoingWebhook(h.id)
    results.value = { ...results.value, [h.id]: r.ok ? `Sent (${r.status}).` : `Failed: ${r.error}` }
  } catch (e) {
    results.value = { ...results.value, [h.id]: `Failed: ${e.message}` }
  }
  await load()
}

const groupName = (id) => groups.value.find((g) => g.id === id)?.name ?? `group ${id}`
const eventNames = (list) => list.map((e) => EVENTS.find(([k]) => k === e)?.[1] ?? e).join(', ')
</script>

<template>
  <h2>Outgoing webhooks</h2>
  <p class="muted small">
    Post ticket events to Slack, Discord, ntfy or any URL. Every way a ticket changes counts: the app, bulk edit, the
    service portal, email in and health checks. Each webhook can be limited to a group and a priority. Failed posts
    are tried twice more.
  </p>

  <div v-if="!form" class="row"><button @click="edit(null)">Add a webhook</button></div>

  <form v-if="form" class="card stack" @submit.prevent="save">
    <h3 style="margin:0">{{ editing.id ? `Edit "${editing.name}"` : 'New webhook' }}</h3>
    <div class="grid2">
      <label>Name <input v-model="form.name" maxlength="100" required placeholder="#helpdesk on Slack" /></label>
      <label>Kind
        <select v-model="form.format">
          <option v-for="(label, k) in FORMATS" :key="k" :value="k">{{ label }}</option>
        </select>
      </label>
    </div>
    <label>URL
      <input v-model="form.url" type="url" :required="!editing.id" autocomplete="off"
             :placeholder="editing.id ? `${editing.url_hint}/… (saved; leave empty to keep)` : URL_HINTS[form.format]" />
    </label>
    <template v-if="form.format === 'json'">
      <label>Signing secret (optional)
        <input v-model="form.secret" type="password" autocomplete="new-password" :disabled="form.clear_secret"
               :placeholder="editing.has_secret ? 'Saved (leave empty to keep)' : 'Signs each post: X-OneTicket-Signature'" />
      </label>
      <label v-if="editing.has_secret" class="inline small"><input type="checkbox" v-model="form.clear_secret" /> Remove the saved secret</label>
    </template>
    <fieldset class="stack">
      <legend>Events</legend>
      <label v-for="[k, label] in EVENTS" :key="k" class="inline"><input type="checkbox" :value="k" v-model="form.events" /> {{ label }}</label>
    </fieldset>
    <div class="grid2">
      <label>Only tickets in
        <select v-model="form.group_id">
          <option value="">Any group</option>
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
      </label>
      <label>Only priority
        <select v-model="form.max_priority">
          <option value="">Any priority</option>
          <option v-for="p in 4" :key="p" :value="p">P{{ p }}{{ p > 1 ? ` or more urgent` : '' }}</option>
        </select>
      </label>
    </div>
    <label class="inline"><input type="checkbox" v-model="form.enabled" /> Enabled</label>
    <p class="muted small">The URL and secret are stored encrypted and never shown again: Slack and Discord URLs are secrets themselves.</p>
    <div class="row">
      <button :disabled="!form.events.length">Save</button>
      <button type="button" class="secondary" @click="editing = form = null">Cancel</button>
      <span v-if="error" class="error">{{ error }}</span>
    </div>
  </form>

  <div v-for="h in hooks" :key="h.id" class="card stack">
    <div class="row between">
      <div>
        <strong>{{ h.name }}</strong>
        <span class="muted small"> · {{ FORMATS[h.format] }} · {{ h.url_hint }}</span>
        <span v-if="!h.enabled" class="badge closed">off</span>
      </div>
      <div class="row">
        <button type="button" class="secondary small" @click="test(h)">Send test</button>
        <button type="button" class="secondary small" @click="edit(h)">Edit</button>
        <button type="button" class="secondary small" @click="remove(h)">Delete</button>
      </div>
    </div>
    <p class="small" style="margin:0">
      {{ eventNames(h.events) }}
      <span class="muted"><template v-if="h.group_id"> · only {{ groupName(h.group_id) }}</template><template v-if="h.max_priority"> · P{{ h.max_priority }}{{ h.max_priority > 1 ? ' or more urgent' : '' }} only</template></span>
    </p>
    <p v-if="h.last_sent_at" class="small" style="margin:0">
      Last sent {{ when(h.last_sent_at) }}:
      <span v-if="h.last_error" class="error">{{ h.last_error }}</span>
      <span v-else class="ok">{{ h.last_status }}</span>
    </p>
    <p v-if="results[h.id]" class="small" style="margin:0">{{ results[h.id] }}</p>
  </div>
  <p v-if="!hooks.length && !form" class="muted">No outgoing webhooks yet.</p>
</template>
