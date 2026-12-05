<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'

const groups = ref([])
const name = ref('')
const description = ref('')
const error = ref('')

const load = async () => (groups.value = await api.groups())
onMounted(load)

async function create() {
  error.value = ''
  try {
    await api.createGroup({ name: name.value, description: description.value })
    name.value = description.value = ''
    load()
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <h2>Groups</h2>
  <form class="row card" @submit.prevent="create">
    <input v-model="name" placeholder="New group name" required />
    <input v-model="description" placeholder="Description (optional)" />
    <button>Add group</button>
    <span v-if="error" class="error">{{ error }}</span>
  </form>
  <div class="table-wrap">
  <table class="tickets">
    <thead><tr><th>Name</th><th>Description</th><th>Members</th><th></th></tr></thead>
    <tbody>
      <tr v-for="g in groups" :key="g.id">
        <td><RouterLink :to="`/settings/groups/${g.id}`">{{ g.name }}</RouterLink></td>
        <td>{{ g.description || '—' }}</td>
        <td>{{ g.member_count }}</td>
        <td>
          <span v-if="g.grants_admin" class="badge open">grants admin</span>
          <span v-if="g.is_assignment" class="badge">assignment</span>
          <span v-if="g.is_assignment && g.auto_assign !== 'off'" class="badge">auto-assign</span>
          <span v-if="g.is_system" class="badge">built-in</span>
        </td>
      </tr>
    </tbody>
  </table>
  </div>
</template>
