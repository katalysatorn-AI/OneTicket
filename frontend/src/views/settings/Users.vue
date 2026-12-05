<script setup>
import { ref, onMounted } from 'vue'
import { api, displayName } from '../../api'
import ProfileFields from '../../components/ProfileFields.vue'

const users = ref([])
const groups = ref([])
const error = ref('')
const showNew = ref(false)
const blank = () => ({ username: '', password: '', group_ids: [], display_name: '', email: '', job_title: '', department: '', phone: '' })
const form = ref(blank())
const settings = ref(null)
const settingsMsg = ref('')

const load = async () => (users.value = await api.users())
onMounted(async () => {
  load()
  groups.value = await api.groups()
  settings.value = await api.accountSettings()
})

async function saveSettings() {
  settingsMsg.value = ''
  try {
    settings.value = await api.updateAccountSettings(settings.value)
    settingsMsg.value = 'Saved.'
  } catch (e) {
    settingsMsg.value = e.message
  }
}

async function create() {
  error.value = ''
  try {
    await api.createUser({ ...form.value, password: form.value.password || null })
    form.value = blank()
    showNew.value = false
    load()
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <div class="row between">
    <h2>Users</h2>
    <button @click="showNew = !showNew">{{ showNew ? 'Cancel' : 'Add user' }}</button>
  </div>

  <div v-if="settings" class="card stack">
    <label class="inline">
      <input type="checkbox" v-model="settings.users_can_change_email" @change="saveSettings" />
      Let users change their own email
      <span v-if="settingsMsg" class="muted small">{{ settingsMsg }}</span>
    </label>
    <p class="muted small">Off by default. SSO never links a sign-in to an account by an email the user set themselves; an administrator must save that email on the user before SSO can link it. Name and email that come from an identity provider can't be changed by anyone.</p>
  </div>

  <form v-if="showNew" class="card stack" @submit.prevent="create">
    <div class="grid2">
      <label>Username <input v-model="form.username" autocomplete="off" required /></label>
      <label>Initial password <span class="hint">Leave blank for an SSO-only user</span>
        <input v-model="form.password" type="password" autocomplete="new-password" minlength="8" />
      </label>
    </div>
    <ProfileFields v-model="form" />
    <div class="stack">
      <span class="small">Groups</span>
      <div class="row">
        <label v-for="g in groups" :key="g.id" class="inline">
          <input type="checkbox" :value="g.id" v-model="form.group_ids" /> {{ g.name }}
        </label>
      </div>
    </div>
    <div class="row"><button>Create user</button><span v-if="error" class="error">{{ error }}</span></div>
  </form>

  <div class="table-wrap">
  <table class="tickets">
    <thead><tr><th>Username</th><th>Name</th><th>Job title</th><th>Email</th><th></th></tr></thead>
    <tbody>
      <tr v-for="u in users" :key="u.id" :class="{ inactive: !u.is_active }">
        <td><RouterLink :to="`/settings/users/${u.id}`" class="mono">{{ u.username }}</RouterLink>
          <span v-if="u.is_service" class="badge" title="A service account: can't sign in; acts only through its API tokens">service</span></td>
        <td>{{ displayName(u) }}</td>
        <td>{{ u.job_title || '—' }}</td>
        <td>{{ u.email || '—' }}</td>
        <td>
          <span v-if="u.is_admin" class="badge open">admin</span>
          <span v-if="!u.has_password" class="badge">SSO only</span>
          <span v-if="!u.is_active" class="badge closed">disabled</span>
        </td>
      </tr>
    </tbody>
  </table>
  </div>
</template>
