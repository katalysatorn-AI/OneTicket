<script setup>
import { ref, watch } from 'vue'
import { api, PROFILE_FIELDS } from '../../api'
import { session } from '../../session'
import ProfileFields from '../../components/ProfileFields.vue'
import PasswordForm from '../../components/PasswordForm.vue'

const props = defineProps({ id: String })
const user = ref(null)
const form = ref({})
const msg = ref('')
const error = ref('')

async function load() {
  const u = await api.user(props.id)
  user.value = u
  form.value = {
    ...Object.fromEntries(PROFILE_FIELDS.map((f) => [f.key, u[f.key] || ''])),
    is_admin: u.is_admin,
    is_active: u.is_active,
  }
}
watch(() => props.id, load, { immediate: true })

async function save() {
  msg.value = error.value = ''
  try {
    await api.updateUser(props.id, form.value)
    await load()
    msg.value = 'Saved.'
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <template v-if="user">
    <p><RouterLink to="/settings/users">← Users</RouterLink></p>
    <div class="card stack">
      <h2><span class="mono">{{ user.username }}</span></h2>
      <p class="muted small">
        Created {{ user.created_at }} · signs in with {{ user.auth_provider }}
        <template v-if="user.groups.length"> · Groups: {{ user.groups.map((g) => g.name).join(', ') }}</template>
      </p>
      <form class="stack" @submit.prevent="save">
        <ProfileFields v-model="form" />
        <div class="row">
          <label class="inline"><input type="checkbox" v-model="form.is_admin" :disabled="user.id === session.user.id" /> Administrator</label>
          <label class="inline"><input type="checkbox" v-model="form.is_active" :disabled="user.id === session.user.id" /> Active (can sign in)</label>
        </div>
        <div class="row">
          <button>Save</button>
          <span v-if="msg" class="ok">{{ msg }}</span>
          <span v-if="error" class="error">{{ error }}</span>
        </div>
      </form>
    </div>
    <div v-if="user.auth_provider === 'local'" class="card stack">
      <h2>{{ user.id === session.user.id ? 'Change password' : 'Reset password' }}</h2>
      <p v-if="user.id !== session.user.id" class="muted small">Setting a new password signs this user out everywhere.</p>
      <PasswordForm :user-id="user.id" :require-current="user.id === session.user.id" />
    </div>
  </template>
</template>
