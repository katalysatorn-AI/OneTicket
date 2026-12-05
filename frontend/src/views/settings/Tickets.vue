<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'

// When resolved tickets close by themselves. Nobody closes tickets by hand,
// and closed tickets are read-only.
// Also the default assignment group new tickets get when none is chosen.
const form = ref(null)
const groups = ref([])
const msg = ref('')
const error = ref('')

onMounted(async () => {
  const [settings, all] = await Promise.all([api.ticketSettings(), api.groups()])
  groups.value = all.filter((g) => g.is_assignment)
  form.value = { ...settings, default_assignment_group_id: settings.default_assignment_group_id ?? '' }
})

async function save() {
  msg.value = error.value = ''
  try {
    const saved = await api.updateTicketSettings({
      close_after_days: Number(form.value.close_after_days),
      default_assignment_group_id: form.value.default_assignment_group_id || null,
    })
    form.value = { ...saved, default_assignment_group_id: saved.default_assignment_group_id ?? '' }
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
    <label>Default assignment group
      <select v-model="form.default_assignment_group_id">
        <option value="">None</option>
        <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
      </select>
      <span class="hint">
        New tickets get this group when nobody picks one, including tickets opened by health checks and webhooks.
        The new-ticket form starts with it selected; choosing <em>None</em> there still creates a ticket without a group.
        Only assignment groups can be chosen (mark one in <RouterLink to="/settings/groups">Groups</RouterLink>).
      </span>
    </label>
    <div class="row">
      <button>Save</button>
      <span v-if="msg" class="ok">{{ msg }}</span>
      <span v-if="error" class="error">{{ error }}</span>
    </div>
  </form>
</template>
