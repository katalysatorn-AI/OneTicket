<script setup>
import { ref, computed, onMounted } from 'vue'
import { api } from '../../api'
import { session } from '../../session'

const DEFAULT_PORTS = { none: 25, starttls: 587, tls: 465 }

const saved = ref(null)
const form = ref(null)
const msg = ref('')
const error = ref('')
const testTo = ref(session.user?.email || '')
const testMsg = ref('')
const testError = ref('')
const testing = ref(false)

function show(s) {
  saved.value = s
  form.value = {
    enabled: s.enabled,
    host: s.host,
    port: s.port,
    tls_mode: s.tls_mode,
    username: s.username || '',
    password: '',
    clear_password: false,
    from_address: s.from_address,
    from_name: s.from_name || '',
  }
}
onMounted(async () => show(await api.smtp()))

// The test uses the saved settings, so ask for a save first if the form changed.
const dirty = computed(() => {
  if (!saved.value || !form.value) return false
  const f = form.value, s = saved.value
  return f.enabled !== s.enabled || f.host !== s.host || Number(f.port) !== s.port ||
    f.tls_mode !== s.tls_mode || f.username !== (s.username || '') || f.password !== '' ||
    f.clear_password || f.from_address !== s.from_address || f.from_name !== (s.from_name || '')
})

function modeChanged() {
  // Follow the mode's usual port unless a custom one was typed.
  if (Object.values(DEFAULT_PORTS).includes(Number(form.value.port))) {
    form.value.port = DEFAULT_PORTS[form.value.tls_mode]
  }
}

async function save() {
  msg.value = error.value = ''
  try {
    show(await api.updateSmtp({ ...form.value, port: Number(form.value.port) }))
    msg.value = 'Saved.'
  } catch (e) {
    error.value = e.message
  }
}

async function test() {
  testMsg.value = testError.value = ''
  testing.value = true
  try {
    const r = await api.testSmtp(testTo.value)
    testMsg.value = `Test email sent to ${r.sent_to}.`
  } catch (e) {
    testError.value = e.message
  } finally {
    testing.value = false
  }
}
</script>

<template>
  <h2>Email (SMTP)</h2>
  <p class="muted small">The mail server OneTicket sends email through.</p>
  <template v-if="form">
    <form class="card stack" @submit.prevent="save">
      <label class="inline"><input type="checkbox" v-model="form.enabled" /> Enable sending email</label>
      <div class="grid2">
        <label>Host <input v-model="form.host" placeholder="smtp.example.com" :required="form.enabled" /></label>
        <label>Security
          <select v-model="form.tls_mode" @change="modeChanged">
            <option value="starttls">STARTTLS (usually port 587)</option>
            <option value="tls">TLS / SMTPS (usually port 465)</option>
            <option value="none">None, unencrypted (trusted relays only)</option>
          </select>
        </label>
        <label>Port <input v-model="form.port" type="number" min="1" max="65535" required /></label>
        <span></span>
        <label>Username <input v-model="form.username" autocomplete="off" placeholder="Leave empty for no login" /></label>
        <label>Password
          <input v-model="form.password" type="password" autocomplete="new-password"
                 :disabled="form.clear_password"
                 :placeholder="saved.has_password ? 'Saved (leave empty to keep)' : ''" />
        </label>
        <label>From address <input v-model="form.from_address" type="email" placeholder="oneticket@example.com" :required="form.enabled" /></label>
        <label>From name <input v-model="form.from_name" placeholder="OneTicket" /></label>
      </div>
      <label v-if="saved.has_password" class="inline small">
        <input type="checkbox" v-model="form.clear_password" /> Remove the saved password
      </label>
      <p class="muted small">The password is stored encrypted and is never shown again after saving.</p>
      <div class="row">
        <button>Save</button>
        <span v-if="msg" class="ok">{{ msg }}</span>
        <span v-if="error" class="error">{{ error }}</span>
      </div>
    </form>

    <form class="card stack" @submit.prevent="test">
      <h3 style="margin:0">Send a test email</h3>
      <p class="muted small" style="margin:0">Uses the saved settings, even before sending is enabled.</p>
      <div class="row">
        <input v-model="testTo" type="email" placeholder="you@example.com" required />
        <button :disabled="testing || dirty">{{ testing ? 'Sending…' : 'Send test email' }}</button>
      </div>
      <span v-if="dirty" class="muted small">Save your changes first.</span>
      <span v-if="testMsg" class="ok">{{ testMsg }}</span>
      <span v-if="testError" class="error">{{ testError }}</span>
    </form>
  </template>
</template>
