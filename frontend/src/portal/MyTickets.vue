<script setup>
import { ref, watch } from 'vue'
import { portalApi } from './api'
import { STATUS_LABELS } from './forms'

const show = ref('open')
const tickets = ref(null)
const error = ref('')
const when = (iso) => new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })

watch(
  show,
  async (s) => {
    tickets.value = null
    try {
      tickets.value = await portalApi.tickets(s)
    } catch (e) {
      error.value = e.message
    }
  },
  { immediate: true },
)
</script>

<template>
  <div class="stack">
    <div class="row between">
      <h1>My tickets</h1>
      <div class="tabs" role="tablist">
        <button v-for="s in [['open', 'Open'], ['done', 'Resolved'], ['all', 'All']]" :key="s[0]" type="button" role="tab"
                :aria-selected="show === s[0]" :class="{ active: show === s[0] }" @click="show = s[0]">{{ s[1] }}</button>
      </div>
    </div>
    <p v-if="error" class="error">{{ error }}</p>
    <p v-else-if="!tickets" class="muted">Loading…</p>
    <div v-else class="table-wrap card">
      <table class="portal-tickets">
        <thead><tr><th>Ticket</th><th>Request</th><th>Status</th><th>Raised</th><th>Last update</th></tr></thead>
        <tbody>
          <tr v-for="t in tickets" :key="t.id">
            <td><RouterLink :to="`/tickets/${t.id}`" class="mono">{{ t.id }}</RouterLink></td>
            <td><RouterLink :to="`/tickets/${t.id}`">{{ t.title }}</RouterLink><div v-if="t.form" class="muted small">{{ t.form }}</div></td>
            <td><span :class="['badge', t.status]">{{ STATUS_LABELS[t.status] || t.status }}</span></td>
            <td class="small">{{ when(t.created_at) }}</td>
            <td class="small">{{ when(t.updated_at) }}</td>
          </tr>
          <tr v-if="!tickets.length"><td colspan="5" class="muted">No tickets here. <RouterLink to="/">Raise a request</RouterLink></td></tr>
        </tbody>
      </table>
    </div>
  </div>
</template>
