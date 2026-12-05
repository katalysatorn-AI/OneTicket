<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'

// Picks one CI. v-model is a CI object ({ id, name, kind, status }) or null.
// Typing searches CIs by name, or by ID ("CI00001"). `exclude` hides one CI
// (e.g. the CI being edited, which can't be its own parent). Retired CIs
// are left out with `hide-retired`: they can't get new tickets or children.
// With `allow-create`, a new CI can be made on the spot (name, kind, owner
// group) and is picked straight away; `create-name` suggests its name.
const model = defineModel({ default: null })
const props = defineProps({
  exclude: { type: String, default: '' },
  placeholder: { type: String, default: 'Search Configuration Items by name or ID…' },
  hideRetired: { type: Boolean, default: false },
  allowCreate: { type: Boolean, default: false },
  createName: { type: String, default: '' },
})

// Creating a new CI.
const creating = ref(null) // null, or { name, kind_id, owner_group_id }
const kinds = ref([])
const groups = ref([])
const createError = ref('')
async function startCreate() {
  createError.value = ''
  creating.value = { name: query.value.trim() || props.createName, kind_id: '', owner_group_id: '' }
  if (!kinds.value.length) kinds.value = await api.ciKinds().catch(() => [])
  if (!groups.value.length) groups.value = await api.groups().catch(() => [])
}
async function create() {
  createError.value = ''
  const f = creating.value
  try {
    const c = await api.createCi({
      name: f.name.trim(),
      kind_id: f.kind_id ? Number(f.kind_id) : null,
      owner_group_id: f.owner_group_id ? Number(f.owner_group_id) : null,
    })
    creating.value = null
    pick(c)
  } catch (e) {
    createError.value = e.message
  }
}

const query = ref('')
const results = ref([])
const searched = ref('')
const changing = ref(false)

let timer
watch(query, (q) => {
  clearTimeout(timer)
  if (!q.trim()) {
    results.value = []
    searched.value = ''
    return
  }
  timer = setTimeout(async () => {
    const found = await api.cis({ q }).catch(() => [])
    if (q !== query.value) return // a newer search is on its way
    results.value = found
      .filter((c) => c.id !== props.exclude && !(props.hideRetired && c.status === 'retired'))
      .slice(0, 8)
    searched.value = q
  }, 200)
})

function pick(c) {
  model.value = { id: c.id, name: c.name, kind: c.kind, status: c.status }
  query.value = ''
  changing.value = false
}
</script>

<template>
  <div class="picker">
    <div v-if="creating" class="stack create-ci">
      <label>Name <input v-model="creating.name" required maxlength="200" /></label>
      <div class="row">
        <label class="grow">Kind
          <select v-model="creating.kind_id">
            <option value="">—</option>
            <option v-for="k in kinds" :key="k.id" :value="k.id">{{ k.name }}</option>
          </select>
        </label>
        <label class="grow">Owner group
          <select v-model="creating.owner_group_id">
            <option value="">—</option>
            <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
          </select>
        </label>
      </div>
      <div class="row">
        <button type="button" :disabled="!creating.name.trim()" @click="create">Create and link</button>
        <button type="button" class="link" @click="creating = null">Cancel</button>
        <span v-if="createError" class="error small">{{ createError }}</span>
      </div>
    </div>
    <div v-else-if="model && !changing" class="row">
      <span><span class="mono">{{ model.id }}</span> {{ model.name }}</span>
      <button type="button" class="link" @click="changing = true">Change</button>
      <button type="button" class="link" @click="model = null">Remove</button>
    </div>
    <template v-else>
      <div class="row">
        <input v-model="query" type="search" :placeholder="placeholder" @keydown.enter.prevent />
        <button v-if="allowCreate" type="button" class="link small nowrap" @click="startCreate">+ New Configuration Item</button>
        <button v-if="changing" type="button" class="link" @click="changing = false; query = ''">Cancel</button>
      </div>
      <ul v-if="query.trim() && searched" class="picker-results">
        <li v-for="c in results" :key="c.id">
          <button type="button" class="link" @click="pick(c)"><span class="mono">{{ c.id }}</span> {{ c.name }}</button>
          <span class="muted small">{{ [c.kind, c.status !== 'active' ? c.status : ''].filter(Boolean).join(' · ') }}</span>
        </li>
        <li v-if="!results.length" class="muted">No Configuration Items match “{{ searched.trim() }}”.
          <button v-if="allowCreate" type="button" class="link" @click="startCreate">Create “{{ searched.trim() }}”</button>
        </li>
      </ul>
    </template>
  </div>
</template>
