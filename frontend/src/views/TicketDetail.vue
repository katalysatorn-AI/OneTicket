<script setup>
import { ref, watch, onMounted } from 'vue'
import { api, STATUSES, statusLabel } from '../api'
import ContactPicker from '../components/ContactPicker.vue'

const props = defineProps({ id: String })
const ticket = ref(null)
const users = ref([])
const error = ref('')
const childTitle = ref('')

async function load() {
  error.value = ''
  try {
    ticket.value = await api.ticket(props.id)
  } catch (e) {
    error.value = e.status === 404 ? `${props.id} not found` : e.message
  }
}
watch(() => props.id, load, { immediate: true })
onMounted(async () => (users.value = await api.users().catch(() => [])))

async function patch(fields) {
  try {
    await api.updateTicket(props.id, fields)
    load()
  } catch (e) {
    error.value = e.message
  }
}

async function addChild() {
  try {
    await api.createTicket({ title: childTitle.value, parent_id: props.id })
    childTitle.value = ''
    load()
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <p v-if="error" class="error">{{ error }}</p>
  <template v-if="ticket">
    <nav class="crumbs">
      <RouterLink to="/tickets">Tickets</RouterLink>
      <template v-for="a in ticket.ancestors" :key="a.id">
        › <RouterLink :to="`/tickets/${a.id}`">{{ a.id }}</RouterLink>
      </template>
      › <span class="mono">{{ ticket.id }}</span>
    </nav>

    <div class="card stack">
      <h1><span class="mono muted">{{ ticket.id }}</span> {{ ticket.title }}</h1>
      <div class="row">
        <label class="inline">Status
          <select :value="ticket.status" @change="patch({ status: $event.target.value })">
            <option v-for="s in STATUSES" :key="s" :value="s">{{ statusLabel(s) }}</option>
          </select>
        </label>
        <label class="inline">Assignee
          <select :value="ticket.assignee_id ?? ''" @change="patch({ assignee_id: $event.target.value ? Number($event.target.value) : null })">
            <option value="">Unassigned</option>
            <option v-for="u in users.filter((u) => u.is_active || u.id === ticket.assignee_id)" :key="u.id" :value="u.id">{{ u.display_name || u.username }}</option>
          </select>
        </label>
      </div>
      <div class="field">
        <span>Affected user / caller</span>
        <ContactPicker :model-value="ticket.contact" @update:model-value="patch({ contact_id: $event?.id ?? null })" />
      </div>
      <p class="description">{{ ticket.description || 'No description.' }}</p>
      <p class="muted small">Opened by {{ ticket.created_by || 'a deleted user' }} · {{ ticket.created_at }} · updated {{ ticket.updated_at }}</p>
    </div>

    <h2>Cascaded tickets</h2>
    <ul class="children">
      <li v-for="c in ticket.children" :key="c.id">
        <RouterLink :to="`/tickets/${c.id}`" class="mono">{{ c.id }}</RouterLink>
        {{ c.title }}
        <span :class="['badge', c.status]">{{ statusLabel(c.status) }}</span>
        <span v-if="c.child_count" class="muted small">+{{ c.child_count }}</span>
      </li>
      <li v-if="!ticket.children.length" class="muted">None yet.</li>
    </ul>
    <form class="row" @submit.prevent="addChild">
      <input v-model="childTitle" placeholder="Cascade a new ticket from this one…" required />
      <button>Add</button>
    </form>
  </template>
</template>
