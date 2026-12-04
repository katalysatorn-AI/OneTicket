<script setup>
import { ref, watch } from 'vue'
import { api, STATUSES, statusLabel } from '../api'
import ContactPicker from '../components/ContactPicker.vue'

const tickets = ref([])
const status = ref('')
const topLevelOnly = ref(true)
const error = ref('')
const showNew = ref(false)
const newTitle = ref('')
const newDescription = ref('')
const newContact = ref(null)

async function load() {
  const params = {}
  if (status.value) params.status = status.value
  if (topLevelOnly.value) params.parent = 'none'
  try {
    tickets.value = await api.tickets(params)
  } catch (e) {
    error.value = e.message
  }
}
watch([status, topLevelOnly], load, { immediate: true })

async function create() {
  try {
    await api.createTicket({
      title: newTitle.value,
      description: newDescription.value,
      contact_id: newContact.value?.id ?? null,
    })
    newTitle.value = newDescription.value = ''
    newContact.value = null
    showNew.value = false
    load()
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <div class="row between">
    <h1>Tickets</h1>
    <button @click="showNew = !showNew">{{ showNew ? 'Cancel' : 'New ticket' }}</button>
  </div>

  <form v-if="showNew" class="card stack" @submit.prevent="create">
    <label>Title <input v-model="newTitle" required /></label>
    <div class="field"><span>Affected user / caller</span><ContactPicker v-model="newContact" /></div>
    <label>Description <textarea v-model="newDescription" rows="4" /></label>
    <button>Create</button>
  </form>

  <div class="row filters">
    <select v-model="status">
      <option value="">All statuses</option>
      <option v-for="s in STATUSES" :key="s" :value="s">{{ statusLabel(s) }}</option>
    </select>
    <label class="inline"><input type="checkbox" v-model="topLevelOnly" /> Top-level only</label>
  </div>

  <p v-if="error" class="error">{{ error }}</p>
  <table class="tickets">
    <thead>
      <tr><th>ID</th><th>Title</th><th>Status</th><th>Caller</th><th>Assignee</th><th>Children</th></tr>
    </thead>
    <tbody>
      <tr v-for="t in tickets" :key="t.id">
        <td><RouterLink :to="`/tickets/${t.id}`" class="mono">{{ t.id }}</RouterLink></td>
        <td>{{ t.title }}</td>
        <td><span :class="['badge', t.status]">{{ statusLabel(t.status) }}</span></td>
        <td>{{ t.contact?.name || '—' }}</td>
        <td>{{ t.assignee || '—' }}</td>
        <td>{{ t.child_count || '' }}</td>
      </tr>
      <tr v-if="!tickets.length"><td colspan="6" class="muted">No tickets yet.</td></tr>
    </tbody>
  </table>
</template>
