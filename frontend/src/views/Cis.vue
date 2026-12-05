<script setup>
import { ref, watch, onMounted } from 'vue'
import { api } from '../api'

// Configuration items: the things tickets are about. Filters are kept in
// the component only; the list reloads as they change.
const cis = ref([])
const kinds = ref([])
const groups = ref([])
const filters = ref({ q: '', kind_id: '', status: '', owner_group_id: '', topLevelOnly: false })
const error = ref('')

const STATUSES = ['active', 'maintenance', 'retired']

onMounted(async () => {
  ;[kinds.value, groups.value] = await Promise.all([api.ciKinds().catch(() => []), api.groups().catch(() => [])])
})

let timer
async function load() {
  error.value = ''
  const { topLevelOnly, ...f } = filters.value
  try {
    cis.value = await api.cis({ ...f, parent: topLevelOnly ? 'none' : '' })
  } catch (e) {
    error.value = e.message
  }
}
watch(filters, () => {
  clearTimeout(timer)
  timer = setTimeout(load, 200)
}, { deep: true, immediate: true })
</script>

<template>
  <div class="section-title">
    <h1>Configuration Items</h1>
    <RouterLink to="/cis/new" class="button">New Configuration Item</RouterLink>
  </div>
  <p class="muted small">Configuration items: the services, applications, servers and devices tickets are about.</p>

  <div class="row filters">
    <input v-model="filters.q" type="search" placeholder="Search by name or ID…" />
    <select v-model="filters.kind_id" aria-label="Kind">
      <option value="">Any kind</option>
      <option v-for="k in kinds" :key="k.id" :value="k.id">{{ k.name }}</option>
    </select>
    <select v-model="filters.status" aria-label="Status">
      <option value="">Any status</option>
      <option v-for="s in STATUSES" :key="s" :value="s">{{ s }}</option>
    </select>
    <select v-model="filters.owner_group_id" aria-label="Owner group">
      <option value="">Any owner</option>
      <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
    </select>
    <label class="inline"><input v-model="filters.topLevelOnly" type="checkbox" /> Top-level only</label>
  </div>
  <p v-if="error" class="error">{{ error }}</p>

  <div class="table-wrap">
  <table class="tickets">
    <thead><tr><th>ID</th><th>Name</th><th>Kind</th><th>Status</th><th>Owner</th><th>Children</th></tr></thead>
    <tbody>
      <tr v-for="c in cis" :key="c.id" :class="{ inactive: c.status === 'retired' }">
        <td><RouterLink :to="`/cis/${c.id}`" class="mono">{{ c.id }}</RouterLink></td>
        <td><RouterLink :to="`/cis/${c.id}`">{{ c.name }}</RouterLink></td>
        <td>{{ c.kind || '—' }}</td>
        <td><span class="badge" :class="`ci-${c.status}`">{{ c.status }}</span></td>
        <td>{{ c.owner_group || '—' }}</td>
        <td>{{ c.child_count || '' }}</td>
      </tr>
      <tr v-if="!cis.length"><td colspan="6" class="muted">No Configuration Items found.</td></tr>
    </tbody>
  </table>
  </div>
</template>
