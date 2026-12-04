<script setup>
import { ref, onMounted } from 'vue'
import { api, displayName } from '../../api'
import ProfileFields from '../../components/ProfileFields.vue'

const users = ref([])
const error = ref('')
const showNew = ref(false)
const blank = () => ({ username: '', password: '', is_admin: false, display_name: '', email: '', job_title: '', department: '', phone: '' })
const form = ref(blank())

const load = async () => (users.value = await api.users())
onMounted(load)

async function create() {
  error.value = ''
  try {
    await api.createUser(form.value)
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

  <form v-if="showNew" class="card stack" @submit.prevent="create">
    <div class="grid2">
      <label>Username <input v-model="form.username" autocomplete="off" required /></label>
      <label>Initial password <input v-model="form.password" type="password" autocomplete="new-password" minlength="8" required /></label>
    </div>
    <ProfileFields v-model="form" />
    <label class="inline"><input type="checkbox" v-model="form.is_admin" /> Administrator</label>
    <div class="row"><button>Create user</button><span v-if="error" class="error">{{ error }}</span></div>
  </form>

  <table class="tickets">
    <thead><tr><th>Username</th><th>Name</th><th>Job title</th><th>Email</th><th>Role</th></tr></thead>
    <tbody>
      <tr v-for="u in users" :key="u.id" :class="{ inactive: !u.is_active }">
        <td><RouterLink :to="`/settings/users/${u.id}`" class="mono">{{ u.username }}</RouterLink></td>
        <td>{{ displayName(u) }}</td>
        <td>{{ u.job_title || '—' }}</td>
        <td>{{ u.email || '—' }}</td>
        <td>
          <span v-if="u.is_admin" class="badge open">admin</span>
          <span v-if="!u.is_active" class="badge closed">disabled</span>
        </td>
      </tr>
    </tbody>
  </table>
</template>
