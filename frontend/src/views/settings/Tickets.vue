<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'

// When resolved tickets close by themselves. Nobody closes tickets by hand,
// and closed tickets are read-only.
const form = ref(null)
const msg = ref('')
const error = ref('')

onMounted(async () => (form.value = await api.ticketSettings()))

async function save() {
  msg.value = error.value = ''
  try {
    form.value = await api.updateTicketSettings({ close_after_days: Number(form.value.close_after_days) })
    msg.value = 'Saved.'
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <h2>Tickets</h2>
  <p class="muted small">
    Resolvers set a ticket to <strong>resolved</strong>, never to closed. A resolved ticket closes by itself after the
    number of days below, unless it's reopened first. A <strong>closed</strong> ticket is read-only: no edits, notes or
    new child or parent tickets. If the problem comes back, it gets a new ticket (health checks do this too).
  </p>
  <form v-if="form" class="card stack" @submit.prevent="save">
    <label>Close resolved tickets after
      <span class="row"><input v-model="form.close_after_days" type="number" min="1" max="365" required style="width:7em" /> days</span>
      <span class="hint">Between 1 and 365. A change applies to tickets that are already resolved, counted from when they were resolved.</span>
    </label>
    <div class="row">
      <button>Save</button>
      <span v-if="msg" class="ok">{{ msg }}</span>
      <span v-if="error" class="error">{{ error }}</span>
    </div>
  </form>
</template>
