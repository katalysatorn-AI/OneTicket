<script setup>
// Webhook health checks (Settings › Health checks): another system, such as
// Pangolin, calls a secret URL when a service goes down or comes back, and
// OneTicket opens or resolves a ticket for that service.
import { ref, onMounted, onUnmounted } from 'vue'
import { api } from '../api'
import CiPicker from './CiPicker.vue'

const hooks = ref([])
const error = ref('')
const adding = ref(false)
const newName = ref('Pangolin')
const copied = ref(null)

async function load() {
  try {
    hooks.value = await api.webhookChecks()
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

async function run(fn) {
  error.value = ''
  try {
    await fn()
    await load()
  } catch (e) {
    error.value = e.message
  }
}

const add = () =>
  run(async () => {
    await api.createWebhookCheck({ name: newName.value })
    adding.value = false
    newName.value = 'Pangolin'
  })

function rename(h) {
  const name = prompt('Name', h.name)
  if (name && name !== h.name) run(() => api.updateWebhookCheck(h.id, { name }))
}

const toggle = (h) => run(() => api.updateWebhookCheck(h.id, { enabled: !h.enabled }))

function newUrl(h) {
  if (confirm(`Make a new URL for ${h.name}? The current one stops working, so update it wherever it's used.`)) {
    run(() => api.updateWebhookCheck(h.id, { new_token: true }))
  }
}

function remove(h) {
  if (confirm(`Delete the webhook ${h.name}? Its URL stops working. Tickets it opened stay as they are.`)) {
    run(() => api.deleteWebhookCheck(h.id))
  }
}

// Linking a service to a CI. Pangolin services are linked by name when one
// CI has the same name; an admin's choice here always wins.
const linking = ref(null) // the service id whose CI is being picked
const picked = ref(null)
function startLink(s) {
  picked.value = null
  linking.value = s.id
}
function linkCi(h, s, body) {
  linking.value = null
  run(() => api.setWebhookServiceCi(h.id, s.id, body))
}
const ciHint = (s) =>
  s.ci_source === 'name' ? 'matched by name' : s.ci_source === 'manual' ? (s.ci ? 'linked by an admin' : 'never linked') : ''

function forget(h, s) {
  if (confirm(`Forget ${s.name}? It's tracked again from its next call.${s.ticket ? ` ${s.ticket} stays as it is.` : ''}`)) {
    run(() => api.forgetWebhookService(h.id, s.id))
  }
}

// The full URL: absolute when the server knows its public URL, otherwise
// this browser's origin (which may not be what Pangolin can reach).
const fullUrl = (h) => (h.url.startsWith('/') ? location.origin + h.url : h.url)

async function copy(h) {
  await navigator.clipboard?.writeText(fullUrl(h))
  copied.value = h.id
  setTimeout(() => (copied.value = null), 1500)
}

function ago(iso) {
  if (!iso) return 'never'
  const s = Math.max(0, Math.round((Date.now() - new Date(iso)) / 1000))
  if (s < 60) return `${s} s ago`
  if (s < 3600) return `${Math.round(s / 60)} min ago`
  if (s < 86400) return `${Math.round(s / 3600)} h ago`
  return new Date(iso).toLocaleString()
}
</script>

<template>
  <div class="row between section-title">
    <h2>Webhooks</h2>
    <button @click="adding = !adding">{{ adding ? 'Cancel' : 'Add webhook' }}</button>
  </div>
  <p class="muted small">
    Let another system tell OneTicket when a service goes down or comes back, for example Pangolin's alerting.
    Each service it reports on gets a ticket when it goes down, resolved automatically when it's back up.
  </p>

  <form v-if="adding" class="card row" @submit.prevent="add">
    <input v-model="newName" placeholder="Name, e.g. Pangolin" required maxlength="100" />
    <button>Create</button>
  </form>
  <p v-if="error" class="error">{{ error }}</p>

  <div v-for="h in hooks" :key="h.id" :class="['card', 'stack', { inactive: !h.enabled }]">
    <div class="row between">
      <div class="row">
        <strong>{{ h.name }}</strong>
        <span v-if="!h.enabled" class="badge monitor-paused">off</span>
        <span class="muted small">last call {{ ago(h.last_received_at) }}</span>
      </div>
      <div class="row small">
        <button class="link" @click="rename(h)">Rename</button>
        <button class="link" @click="toggle(h)">{{ h.enabled ? 'Turn off' : 'Turn on' }}</button>
        <button class="link" @click="newUrl(h)">New URL</button>
        <button class="link danger-text" @click="remove(h)">Delete</button>
      </div>
    </div>

    <div class="field">
      <span>URL <span class="hint">Keep it secret: anyone with it can open and resolve tickets for this webhook.</span></span>
      <div class="row">
        <code class="copy">{{ fullUrl(h) }}</code>
        <button type="button" @click="copy(h)">{{ copied === h.id ? 'Copied' : 'Copy' }}</button>
      </div>
      <span class="hint">Any address that reaches OneTicket works; only the <span class="mono">/api/webhooks/…</span> part matters.
        From a container, the public name may not resolve to somewhere reachable: try the Docker gateway or a shared network.</span>
      <span v-if="h.url.startsWith('/')" class="hint">
        PUBLIC_URL isn't set, so this uses the address you're browsing on. Use an address the caller can reach;
        Pangolin refuses localhost.
      </span>
    </div>

    <details class="small">
      <summary>Set up in Pangolin</summary>
      <ol class="setup">
        <li>In Pangolin, open <b>Alerting</b> and choose <b>Create Rule</b>.</li>
        <li><b>Source</b>: Resource, Site or Health check, and which ones to watch (or all).</li>
        <li><b>Trigger</b>: the <i>status changes</i> one, e.g. <i>Resource status changes</i>, so the same rule reports going down and coming back.
          (Or two rules, e.g. <i>Resource unhealthy</i> and <i>Resource healthy</i>.)</li>
        <li><b>Actions</b>: <b>Webhook</b>, method POST, this URL. Leave the body template off.</li>
        <li>Save, then <b>send a test alert</b>: it shows up under <i>Recent calls</i> below without opening a ticket.</li>
      </ol>
      <p class="muted">Repeat for each source type you want covered. A service is matched by its kind and name in Pangolin,
        so renaming it there starts a new one here. Other tools can call the URL with JSON
        <span class="mono">{"service": "VPN", "status": "down", "message": "…"}</span>, as
        <span class="mono">?service=VPN&amp;status=up</span>, or as an Uptime Kuma webhook.</p>
    </details>

    <div v-if="h.services.length" class="table-wrap">
    <table class="tickets">
      <thead><tr><th>Status</th><th>Service</th><th>Since</th><th>Configuration Item</th><th>Ticket</th><th></th></tr></thead>
      <tbody>
        <tr v-for="s in h.services" :key="s.id">
          <td><span class="badge" :class="`monitor-${s.state}`">{{ s.state }}</span></td>
          <td>
            <div>{{ s.name }}</div>
            <div class="muted small">{{ s.last_status }}<template v-if="s.last_message"> · {{ s.last_message }}</template></div>
          </td>
          <td class="small"><span :title="s.state_changed_at">{{ ago(s.state_changed_at) }}</span></td>
          <td class="small">
            <template v-if="linking === s.id">
              <CiPicker v-model="picked" hide-retired allow-create :create-name="s.name" @update:model-value="(c) => c && linkCi(h, s, { ci_id: c.id })" />
              <button class="link small" @click="linking = null">Cancel</button>
            </template>
            <template v-else>
              <div v-if="s.ci"><RouterLink :to="`/cis/${s.ci}`" class="mono">{{ s.ci }}</RouterLink> {{ s.ci_name }}
                <span v-if="s.ci_maintenance" class="badge maintenance" title="Outages are logged on the CI; no tickets are opened">maintenance</span></div>
              <div v-if="ciHint(s)" class="muted">{{ ciHint(s) }}</div>
              <div class="row">
                <button class="link small" @click="startLink(s)">{{ s.ci ? 'Change' : 'Link Configuration Item' }}</button>
                <button v-if="s.ci" class="link small" @click="linkCi(h, s, { ci_id: null })">Unlink</button>
                <button v-if="s.ci_source === 'manual'" class="link small" @click="linkCi(h, s, { match_by_name: true })">Match by name</button>
              </div>
            </template>
          </td>
          <td><RouterLink v-if="s.ticket" :to="`/tickets/${s.ticket}`" class="mono">{{ s.ticket }}</RouterLink></td>
          <td class="forget"><button class="link small" @click="forget(h, s)">Forget</button></td>
        </tr>
      </tbody>
    </table>
    </div>
    <p v-else class="muted small">No services reported yet.</p>

    <details v-if="h.events.length" class="small">
      <summary>Recent calls ({{ h.events.length }})</summary>
      <ul class="calls">
        <li v-for="e in h.events" :key="e.id">
          <span class="muted" :title="e.received_at">{{ ago(e.received_at) }}</span>
          <strong v-if="e.service">{{ e.service }}</strong>
          <span v-if="e.status" class="mono">{{ e.status }}</span>
          <span :class="{ error: e.outcome.startsWith('rejected') }">{{ e.outcome }}</span>
          <RouterLink v-if="e.ticket" :to="`/tickets/${e.ticket}`" class="mono">{{ e.ticket }}</RouterLink>
          <details v-if="e.payload" class="payload"><summary>body</summary><pre>{{ e.payload }}</pre></details>
        </li>
      </ul>
    </details>
  </div>
  <p v-if="!hooks.length && !adding" class="muted">No webhooks yet.</p>
</template>
