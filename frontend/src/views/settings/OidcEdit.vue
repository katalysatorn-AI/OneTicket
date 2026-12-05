<script setup>
import { ref, computed, watch } from 'vue'
import { useRouter } from 'vue-router'
import { api } from '../../api'

const props = defineProps({ id: String })
const router = useRouter()
const isNew = computed(() => props.id === 'new')
const blank = () => ({
  name: '', slug: '', issuer_url: '', client_id: '', client_secret: '', clear_client_secret: false,
  scopes: 'openid email profile groups', groups_claim: 'groups',
  allow_email_adoption: true, auto_create_users: true, enabled: true,
})
const form = ref(blank())
const saved = ref(null)
const slugTouched = ref(false)
const test = ref(null)
const msg = ref('')
const error = ref('')

watch(() => props.id, async () => {
  test.value = null
  if (isNew.value) {
    form.value = blank()
    saved.value = null
    return
  }
  saved.value = await api.oidcProvider(props.id)
  form.value = { ...blank(), ...saved.value, client_secret: '' }
  slugTouched.value = true
}, { immediate: true })

watch(() => form.value.name, (n) => {
  if (!slugTouched.value) form.value.slug = n.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')
})

async function save() {
  msg.value = error.value = ''
  try {
    const body = { ...form.value }
    if (!body.client_secret) delete body.client_secret
    const p = isNew.value ? await api.createOidcProvider(body) : await api.updateOidcProvider(props.id, body)
    saved.value = p
    form.value = { ...form.value, client_secret: '', clear_client_secret: false }
    msg.value = 'Saved.'
    if (isNew.value) router.replace(`/settings/oidc/${p.id}`)
  } catch (e) {
    error.value = e.message
  }
}
async function runTest() {
  test.value = { message: 'Checking…' }
  test.value = await api.testOidcProvider(props.id).catch((e) => ({ ok: false, message: e.message }))
}
async function destroy() {
  if (!confirm(`Delete ${saved.value.name}? Users linked to it keep their accounts but can't sign in with it, and memberships it synced are removed.`)) return
  try {
    await api.deleteOidcProvider(props.id)
    router.push('/settings/oidc')
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <p><RouterLink to="/settings/oidc">← OIDC providers</RouterLink></p>
  <div class="card stack">
    <h2>{{ isNew ? 'Add OIDC provider' : saved?.name }}</h2>

    <div v-if="saved" class="stack">
      <span class="small">Redirect / callback URL <span class="hint">register this exactly in your provider's client settings</span></span>
      <code class="copy">{{ saved.callback_url }}</code>
    </div>
    <p v-else class="muted small">After saving you'll get the callback URL to register with the provider.</p>

    <form class="stack" @submit.prevent="save">
      <div class="grid2">
        <label>Display name <span class="hint">shown on the login button</span>
          <input v-model="form.name" placeholder="PocketID" required />
        </label>
        <label>Slug <span class="hint">used in the callback URL</span>
          <input v-model="form.slug" @input="slugTouched = true" pattern="[a-z0-9-]+" required />
        </label>
      </div>
      <label>Issuer URL <span class="hint">the provider's base URL; /.well-known/openid-configuration is read from it</span>
        <input v-model="form.issuer_url" type="url" placeholder="https://id.example.com" required />
      </label>
      <div class="grid2">
        <label>Client ID <input v-model="form.client_id" required /></label>
        <label>Client secret
          <span class="hint">{{ saved?.has_client_secret ? 'stored; leave blank to keep it' : 'leave blank for a public (PKCE-only) client' }}</span>
          <input v-model="form.client_secret" type="password" autocomplete="off" />
        </label>
      </div>
      <label v-if="saved?.has_client_secret" class="inline"><input type="checkbox" v-model="form.clear_client_secret" /> Remove stored secret</label>
      <div class="grid2">
        <label>Scopes <span class="hint">space separated; must include openid</span>
          <input v-model="form.scopes" required />
        </label>
        <label>Groups claim <span class="hint">claim holding groups or roles; dots for nesting, e.g. realm_access.roles</span>
          <input v-model="form.groups_claim" required />
        </label>
      </div>
      <label class="inline"><input type="checkbox" v-model="form.enabled" /> Enabled (show on the login page)</label>
      <label class="inline"><input type="checkbox" v-model="form.auto_create_users" /> Create a OneTicket account on first sign-in</label>
      <label class="inline"><input type="checkbox" v-model="form.allow_email_adoption" /> Link to an existing account with the same email</label>
      <p class="muted small">Only when the provider says the email is verified, and only to an account whose email an administrator or a provider set. The provider then manages that account's name and email.</p>
      <p class="muted small" style="margin:0 0 0 24px">
        Only when the provider marks the email as verified. Anyone who controls that email at the provider gets that account,
        so only turn this on for providers you trust.
      </p>
      <div class="row">
        <button>{{ isNew ? 'Create provider' : 'Save' }}</button>
        <button v-if="saved" type="button" class="link" @click="runTest">Test connection</button>
        <button v-if="saved" type="button" class="danger" style="margin-left:auto" @click="destroy">Delete</button>
      </div>
      <p v-if="msg" class="ok">{{ msg }}</p>
      <p v-if="error" class="error">{{ error }}</p>
      <div v-if="test" :class="test.ok === false ? 'error' : test.ok ? 'ok' : 'muted'" class="small">
        {{ test.message }}
        <div v-if="test.claims_supported?.length" class="muted">Claims offered: {{ test.claims_supported.join(', ') }}</div>
      </div>
    </form>
  </div>
</template>
