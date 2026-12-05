<script setup>
import { ref, computed, watch, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { api, PROFILE_FIELDS, sourceLabel, managedFields } from '../../api'
import { session } from '../../session'
import ProfileFields from '../../components/ProfileFields.vue'
import PasswordForm from '../../components/PasswordForm.vue'

const props = defineProps({ id: String })
const router = useRouter()
const user = ref(null)
const form = ref({})
const allGroups = ref([])
const providers = ref([])
const toAdd = ref('')
const msg = ref('')
const error = ref('')
const isMe = computed(() => user.value?.id === session.user.id)

async function load() {
  const u = await api.user(props.id)
  user.value = u
  form.value = {
    ...Object.fromEntries(PROFILE_FIELDS.map((f) => [f.key, u[f.key] || ''])),
    is_active: u.is_active,
  }
}
watch(() => props.id, load, { immediate: true })
onMounted(async () => {
  allGroups.value = await api.groups()
  providers.value = await api.oidcProviders().catch(() => [])
})
const otherGroups = computed(() => {
  const mine = new Set(user.value?.groups.map((g) => g.id))
  return allGroups.value.filter((g) => !mine.has(g.id))
})

async function run(fn, ok) {
  msg.value = error.value = ''
  try {
    await fn()
    await load()
    if (ok) msg.value = ok
  } catch (e) {
    error.value = e.message
  }
}
const confirmEmail = () => run(() => api.updateUser(props.id, { confirm_email: true }), 'Email confirmed.')
const save = () => run(() => api.updateUser(props.id, isMe.value ? { ...form.value, is_active: undefined } : form.value), 'Saved.')
const addGroup = () => run(async () => { await api.addMember(toAdd.value, user.value.id); toAdd.value = '' })
const removeGroup = (g) => run(() => api.removeMember(g.id, user.value.id))
const unlink = (i) => confirm(`Unlink ${i.provider_name}? They can sign in with it again, which may re-link by email.`) && run(() => api.unlinkIdentity(user.value.id, i.id))
const clearPassword = () => confirm('Remove this user\'s password? They will only be able to sign in with SSO.') && run(() => api.clearPassword(user.value.id), 'Password removed.')
async function destroy() {
  if (!confirm(`Permanently delete ${user.value.username}? Their tickets stay but will show no creator or assignee. Disabling the account keeps the history instead.`)) return
  try {
    await api.deleteUser(user.value.id)
    router.push('/settings/users')
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <template v-if="user">
    <p><RouterLink to="/settings/users">← Users</RouterLink></p>
    <div class="card stack">
      <h2><span class="mono">{{ user.username }}</span> <span v-if="user.is_admin" class="badge open">admin</span></h2>
      <p class="muted small">Created {{ user.created_at }}</p>
      <form class="stack" @submit.prevent="save">
        <ProfileFields v-model="form" :locked="managedFields(user)" />
        <p v-if="user.email_self_set && user.email" class="row small">
          <span class="muted">The user set this email themselves, so SSO won't link a sign-in to this account by it.</span>
          <button type="button" class="link" @click="confirmEmail">Confirm email</button>
        </p>
        <label class="inline"><input type="checkbox" v-model="form.is_active" :disabled="isMe" /> Active (can sign in)</label>
        <div class="row">
          <button>Save</button>
          <button v-if="!isMe" type="button" class="danger" @click="destroy">Delete user</button>
          <span v-if="msg" class="ok">{{ msg }}</span>
          <span v-if="error" class="error">{{ error }}</span>
        </div>
      </form>
    </div>

    <div class="card stack">
      <h2>Groups</h2>
      <p class="muted small">Admin rights come from membership of a group that grants admin, such as Administrators.</p>
      <ul class="children">
        <li v-for="g in user.groups" :key="g.id">
          <RouterLink :to="`/settings/groups/${g.id}`">{{ g.name }}</RouterLink>
          <span v-if="g.grants_admin" class="badge open">admin</span>
          <span class="muted small">{{ sourceLabel(g.source, providers) }}</span>
          <button class="link" style="margin-left:auto" @click="removeGroup(g)">Remove</button>
        </li>
        <li v-if="!user.groups.length" class="muted">Not in any groups.</li>
      </ul>
      <form class="row" @submit.prevent="addGroup">
        <select v-model="toAdd" required>
          <option value="" disabled>Add to group…</option>
          <option v-for="g in otherGroups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
        <button :disabled="!toAdd">Add</button>
      </form>
    </div>

    <div class="card stack">
      <h2>Sign-in methods</h2>
      <ul class="children">
        <li>
          Password
          <span class="muted small">{{ user.has_password ? 'set' : 'not set' }}</span>
          <button v-if="user.has_password && user.identities.length" class="link" style="margin-left:auto" @click="clearPassword">Remove password</button>
        </li>
        <li v-for="i in user.identities" :key="i.id">
          {{ i.provider_name }}
          <span class="muted small mono">{{ i.subject }}</span>
          <span class="muted small">last sign-in {{ i.last_login || 'never' }}</span>
          <button class="link" style="margin-left:auto" @click="unlink(i)">Unlink</button>
        </li>
      </ul>
      <h3>{{ isMe ? 'Change password' : user.has_password ? 'Reset password' : 'Set a password' }}</h3>
      <p v-if="!isMe" class="muted small">Setting a new password signs this user out everywhere.</p>
      <PasswordForm :user-id="user.id" :require-current="isMe && user.has_password" @saved="load" />
    </div>
  </template>
</template>
