<script setup>
import { ref, onMounted } from 'vue'
import { api, PROFILE_FIELDS } from '../../api'
import { session } from '../../session'
import ProfileFields from '../../components/ProfileFields.vue'
import PasswordForm from '../../components/PasswordForm.vue'

const form = ref({})
const groups = ref([])
const msg = ref('')
const error = ref('')

onMounted(async () => {
  const u = await api.user(session.user.id)
  groups.value = u.groups
  form.value = Object.fromEntries(PROFILE_FIELDS.map((f) => [f.key, u[f.key] || '']))
})

async function save() {
  msg.value = error.value = ''
  try {
    const u = await api.updateUser(session.user.id, form.value)
    Object.assign(session.user, u)
    msg.value = 'Saved.'
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <div class="card stack">
    <h2>My profile</h2>
    <p class="muted small">Signed in as <span class="mono">{{ session.user.username }}</span>
      <template v-if="groups.length"> · Groups: {{ groups.map((g) => g.name).join(', ') }}</template>
    </p>
    <form class="stack" @submit.prevent="save">
      <ProfileFields v-model="form" />
      <div class="row">
        <button>Save</button>
        <span v-if="msg" class="ok">{{ msg }}</span>
        <span v-if="error" class="error">{{ error }}</span>
      </div>
    </form>
  </div>
  <div class="card stack">
    <h2>{{ session.user.has_password ? 'Change password' : 'Set a password' }}</h2>
    <p v-if="!session.user.has_password" class="muted small">You sign in with SSO. Setting a password also lets you sign in with your username.</p>
    <PasswordForm :user-id="session.user.id" :require-current="session.user.has_password" @saved="session.user.has_password = true" />
  </div>
</template>
