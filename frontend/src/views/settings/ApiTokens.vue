<script setup>
import { ref, computed, onMounted } from 'vue'
import { api } from '../../api'
import { session } from '../../session'
import { EXPIRY_CHOICES, tokenState, curlExample } from '../../tokens'

// API tokens: personal ones for everyone; admins also see every token and
// manage service accounts.
const mine = ref([])
const all = ref([])
const accounts = ref([])
const form = ref({ name: '', expires_in_days: 90, service_account_id: '' })
const account = ref({ username: '', display_name: '' })
const created = ref(null)
const error = ref('')
const accountError = ref('')
const origin = window.location.origin
const isAdmin = computed(() => session.user?.is_admin)
const when = (iso) => (iso ? new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : '—')

async function load() {
  mine.value = await api.tokens()
  if (isAdmin.value) [all.value, accounts.value] = await Promise.all([api.tokens(true), api.serviceAccounts()])
}
onMounted(load)

async function create() {
  error.value = ''
  created.value = null
  try {
    const f = form.value
    created.value = await api.createToken({
      name: f.name,
      expires_in_days: Number(f.expires_in_days),
      service_account_id: f.service_account_id ? Number(f.service_account_id) : null,
    })
    form.value = { name: '', expires_in_days: 90, service_account_id: '' }
    await load()
  } catch (e) {
    error.value = e.message
  }
}
async function revoke(t) {
  if (!confirm(`Revoke “${t.name}” (${t.prefix}…)? Anything using it stops working at once.`)) return
  await api.revokeToken(t.id)
  await load()
}
async function addAccount() {
  accountError.value = ''
  try {
    await api.createServiceAccount(account.value)
    account.value = { username: '', display_name: '' }
    await load()
  } catch (e) {
    accountError.value = e.message
  }
}
async function copy() {
  await navigator.clipboard?.writeText(created.value.token).catch(() => {})
}
</script>

<template>
  <h2>API tokens</h2>
  <p class="muted small">
    For scripts and integrations: send <code>Authorization: Bearer &lt;token&gt;</code> to the API instead of signing in.
    A personal token acts as you, with your rights. Every token expires; revoke one as soon as it's no longer needed.
  </p>

  <div v-if="created" class="card stack notice token-created">
    <strong>Copy the token now: it won't be shown again.</strong>
    <div class="row"><code class="token-value">{{ created.token }}</code><button type="button" @click="copy">Copy</button></div>
    <span class="small muted">Try it: <code>{{ curlExample(origin, created.token) }}</code></span>
    <div><button type="button" class="link" @click="created = null">Done</button></div>
  </div>

  <p v-if="!session.user?.can_create_tokens" class="notice small">
    You can't make API tokens. An administrator can add you to a group whose members can create API tokens.
  </p>
  <form v-if="session.user?.can_create_tokens" class="card stack" @submit.prevent="create">
    <h3 class="card-title">New token</h3>
    <div class="row">
      <label class="grow">Name <input v-model="form.name" required maxlength="100" placeholder="e.g. Backup script" /></label>
      <label>Expires in
        <select v-model="form.expires_in_days"><option v-for="c in EXPIRY_CHOICES" :key="c[0]" :value="c[0]">{{ c[1] }}</option></select>
      </label>
      <label v-if="isAdmin && accounts.length">Acts as
        <select v-model="form.service_account_id">
          <option value="">Me</option>
          <option v-for="a in accounts.filter((a) => a.is_active)" :key="a.id" :value="a.id">{{ a.display_name || a.username }} (service)</option>
        </select>
      </label>
    </div>
    <div class="row">
      <button>Create token</button>
      <span v-if="error" class="error">{{ error }}</span>
    </div>
  </form>

  <div class="card stack">
    <h3 class="card-title">My tokens</h3>
    <div class="table-wrap">
      <table class="tokens">
        <thead><tr><th>Name</th><th>Token</th><th>Created</th><th>Expires</th><th>Last used</th><th></th></tr></thead>
        <tbody>
          <tr v-for="t in mine" :key="t.id" :class="{ muted: tokenState(t) !== 'active' }">
            <td>{{ t.name }}</td>
            <td><code>{{ t.prefix }}…</code></td>
            <td>{{ when(t.created_at) }}</td>
            <td>{{ when(t.expires_at) }}</td>
            <td>{{ when(t.last_used_at) }}</td>
            <td>
              <button v-if="tokenState(t) === 'active'" type="button" class="link danger-text" @click="revoke(t)">Revoke</button>
              <span v-else class="badge">{{ tokenState(t) }}</span>
            </td>
          </tr>
          <tr v-if="!mine.length"><td colspan="6" class="muted">No tokens yet.</td></tr>
        </tbody>
      </table>
    </div>
  </div>

  <template v-if="isAdmin">
    <div class="card stack">
      <h3 class="card-title">Service accounts</h3>
      <p class="muted small">
        Accounts for integrations. They can't sign in: only their tokens act as them. Add them to groups on the
        <RouterLink to="/settings/groups">Groups</RouterLink> page to give them rights, then make a token for them above.
        Deactivate one on the <RouterLink to="/settings/users">Users</RouterLink> page to stop all its tokens.
      </p>
      <div class="table-wrap">
        <table class="tokens">
          <thead><tr><th>Account</th><th>Groups</th><th>Live tokens</th><th>Created</th></tr></thead>
          <tbody>
            <tr v-for="a in accounts" :key="a.id" :class="{ muted: !a.is_active }">
              <td><RouterLink :to="`/settings/users/${a.id}`" class="mono">{{ a.username }}</RouterLink> {{ a.display_name }}
                <span v-if="!a.is_active" class="small">(deactivated)</span></td>
              <td>{{ a.groups || '—' }}</td>
              <td>{{ a.active_tokens }}</td>
              <td>{{ when(a.created_at) }}</td>
            </tr>
            <tr v-if="!accounts.length"><td colspan="4" class="muted">No service accounts.</td></tr>
          </tbody>
        </table>
      </div>
      <form class="row" @submit.prevent="addAccount">
        <label>Username <input v-model="account.username" required maxlength="64" pattern="[A-Za-z0-9._\-]+" placeholder="e.g. backup-bot" /></label>
        <label class="grow">Display name <input v-model="account.display_name" maxlength="100" placeholder="e.g. Backup bot" /></label>
        <button>Add service account</button>
        <span v-if="accountError" class="error">{{ accountError }}</span>
      </form>
    </div>

    <div class="card stack">
      <h3 class="card-title">All tokens</h3>
      <div class="table-wrap">
        <table class="tokens">
          <thead><tr><th>Name</th><th>Acts as</th><th>Token</th><th>Made by</th><th>Expires</th><th>Last used</th><th></th></tr></thead>
          <tbody>
            <tr v-for="t in all" :key="t.id" :class="{ muted: tokenState(t) !== 'active' }">
              <td>{{ t.name }}</td>
              <td>{{ t.user }} <span v-if="t.service" class="badge">service</span></td>
              <td><code>{{ t.prefix }}…</code></td>
              <td>{{ t.created_by || '—' }}</td>
              <td>{{ when(t.expires_at) }}</td>
              <td>{{ when(t.last_used_at) }}</td>
              <td>
                <button v-if="tokenState(t) === 'active'" type="button" class="link danger-text" @click="revoke(t)">Revoke</button>
                <span v-else class="badge" :title="t.revoked_by ? `by ${t.revoked_by}` : ''">{{ tokenState(t) }}</span>
              </td>
            </tr>
            <tr v-if="!all.length"><td colspan="7" class="muted">No tokens.</td></tr>
          </tbody>
        </table>
      </div>
    </div>
  </template>
</template>
