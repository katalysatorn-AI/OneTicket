<script setup>
// Email in (backend mail_in.rs): the IMAP mailbox OneTicket reads. New
// emails become tickets, replies naming a ticket become notes on it.
import { ref, computed, onMounted } from 'vue'
import { api } from '../../api'

const DEFAULT_PORTS = { none: 143, tls: 993 }
const OUTCOMES = { ticket: 'Opened', note: 'Added a note to', ignored: 'Ignored' }

const saved = ref(null)
const form = ref(null)
const groups = ref([])
const msg = ref('')
const error = ref('')
const checking = ref(false)
const checkMsg = ref('')
const checkError = ref('')

function show(s) {
  saved.value = s
  form.value = {
    enabled: s.enabled,
    host: s.host,
    port: s.port,
    tls_mode: s.tls_mode,
    username: s.username,
    password: '',
    clear_password: false,
    folder: s.folder,
    interval_minutes: s.interval_minutes,
    group_id: s.group_id ?? '',
    create_contacts: s.create_contacts,
  }
}
onMounted(async () => {
  ;[groups.value] = await Promise.all([api.groups().catch(() => []), api.mailIn().then(show)])
})

// "Check now" uses the saved settings, so ask for a save first if the form changed.
const dirty = computed(() => {
  if (!saved.value || !form.value) return false
  const f = form.value, s = saved.value
  return f.enabled !== s.enabled || f.host !== s.host || Number(f.port) !== s.port || f.tls_mode !== s.tls_mode ||
    f.username !== s.username || f.password !== '' || f.clear_password || f.folder !== s.folder ||
    Number(f.interval_minutes) !== s.interval_minutes || (f.group_id || null) !== (s.group_id ?? null) ||
    f.create_contacts !== s.create_contacts
})

function modeChanged() {
  if (Object.values(DEFAULT_PORTS).includes(Number(form.value.port))) form.value.port = DEFAULT_PORTS[form.value.tls_mode]
}

async function save() {
  msg.value = error.value = ''
  try {
    show(await api.updateMailIn({
      ...form.value,
      port: Number(form.value.port),
      interval_minutes: Number(form.value.interval_minutes),
      group_id: form.value.group_id ? Number(form.value.group_id) : null,
    }))
    msg.value = 'Saved.'
  } catch (e) {
    error.value = e.message
  }
}

async function checkNow() {
  checkMsg.value = checkError.value = ''
  checking.value = true
  try {
    const r = await api.checkMailIn()
    if (r.error) checkError.value = r.error
    else checkMsg.value = r.handled ? `Read ${r.handled} new email${r.handled === 1 ? '' : 's'}.` : 'No new email.'
    show(await api.mailIn())
  } catch (e) {
    checkError.value = e.message
  } finally {
    checking.value = false
  }
}

const when = (iso) => (iso ? new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : '')
</script>

<template>
  <h2>Email in</h2>
  <p class="muted small">
    A mailbox OneTicket reads over IMAP. A new email opens a ticket, with the sender as its contact and its files
    attached. A reply with a ticket number in the subject (as OneTicket's own emails have) adds a note: a public note
    from a contact on that ticket, an internal one from anyone else. Auto-replies, bounces and mailing lists are
    ignored. Emails are marked read once handled.
  </p>
  <template v-if="form">
    <form class="card stack" @submit.prevent="save">
      <label class="inline"><input type="checkbox" v-model="form.enabled" /> Read this mailbox</label>
      <div class="grid2">
        <label>IMAP host <input v-model="form.host" placeholder="imap.example.com" :required="form.enabled" /></label>
        <label>Security
          <select v-model="form.tls_mode" @change="modeChanged">
            <option value="tls">TLS (usually port 993)</option>
            <option value="none">None, unencrypted (trusted networks only)</option>
          </select>
        </label>
        <label>Port <input v-model="form.port" type="number" min="1" max="65535" required /></label>
        <label>Folder <input v-model="form.folder" required /></label>
        <label>Username <input v-model="form.username" autocomplete="off" :required="form.enabled" /></label>
        <label>Password
          <input v-model="form.password" type="password" autocomplete="new-password" :disabled="form.clear_password"
                 :placeholder="saved.has_password ? 'Saved (leave empty to keep)' : ''" />
        </label>
        <label>Check every (minutes) <input v-model="form.interval_minutes" type="number" min="1" max="60" required /></label>
        <label>New tickets go to
          <select v-model="form.group_id">
            <option value="">The default group (Settings › Tickets)</option>
            <option v-for="g in groups.filter((g) => g.is_assignment)" :key="g.id" :value="g.id">{{ g.name }}</option>
          </select>
        </label>
      </div>
      <label class="inline"><input type="checkbox" v-model="form.create_contacts" /> Make senders who aren't contacts yet into contacts (otherwise their emails are ignored)</label>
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

    <div class="card stack">
      <div class="row between">
        <h3 style="margin:0">Mailbox</h3>
        <button type="button" :disabled="checking || dirty" @click="checkNow">{{ checking ? 'Checking…' : 'Check now' }}</button>
      </div>
      <p class="muted small" style="margin:0">
        <template v-if="saved.last_check_at">Last checked {{ when(saved.last_check_at) }}.</template>
        <template v-else>Not checked yet.</template>
        "Check now" uses the saved settings, even before reading is turned on.
      </p>
      <span v-if="dirty" class="muted small">Save your changes first.</span>
      <span v-if="checkMsg" class="ok">{{ checkMsg }}</span>
      <span v-if="checkError || saved.last_check_error" class="error">{{ checkError || saved.last_check_error }}</span>
      <table v-if="saved.recent.length" class="tickets">
        <thead><tr><th>Received</th><th>From</th><th>Subject</th><th>Result</th></tr></thead>
        <tbody>
          <tr v-for="(m, i) in saved.recent" :key="i">
            <td class="small">{{ when(m.received_at) }}</td>
            <td>{{ m.from_address }}</td>
            <td>{{ m.subject }}</td>
            <td>
              {{ OUTCOMES[m.outcome] || m.outcome }}
              <RouterLink v-if="m.ticket" :to="`/tickets/${m.ticket}`" class="mono">{{ m.ticket }}</RouterLink>
              <span v-if="m.detail" class="muted small"> ({{ m.detail }})</span>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </template>
</template>
