<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'
import Modal from './Modal.vue'

// Picks the affected user / caller for a ticket. v-model is a contact
// object ({ id, name, email }) or null. Typing searches existing contacts;
// when nothing matches, the picker offers to create one in a modal.
const model = defineModel({ default: null })

const query = ref('')
const results = ref([])
const searched = ref('') // the query the current results are for
const open = ref(false)
const changing = ref(false) // searching for a replacement while one is set

const creating = ref(false)
const newName = ref('')
const newEmail = ref('')
const error = ref('')

let timer
watch(query, (q) => {
  clearTimeout(timer)
  if (!q.trim()) {
    results.value = []
    searched.value = ''
    return
  }
  timer = setTimeout(async () => {
    const found = await api.contacts(q).catch(() => [])
    if (q !== query.value) return // a newer search is on its way
    results.value = found.slice(0, 8)
    searched.value = q
  }, 200)
})

function pick(c) {
  model.value = { id: c.id, name: c.name, email: c.email }
  query.value = ''
  open.value = false
  changing.value = false
}

function startCreate() {
  // Pre-fill whichever field the search looks like.
  const q = query.value.trim()
  newName.value = q.includes('@') ? '' : q
  newEmail.value = q.includes('@') ? q : ''
  error.value = ''
  creating.value = true
}

async function create() {
  error.value = ''
  try {
    pick(await api.createContact({ name: newName.value, email: newEmail.value }))
    creating.value = false
  } catch (e) {
    error.value = e.message
  }
}

function cancelChange() {
  changing.value = false
  query.value = ''
}
</script>

<template>
  <div class="picker">
    <div v-if="model && !changing" class="row">
      <span>{{ model.name }}<span v-if="model.email" class="muted"> &lt;{{ model.email }}&gt;</span></span>
      <button type="button" class="link" @click="changing = true">Change</button>
      <button type="button" class="link" @click="model = null">Remove</button>
    </div>
    <template v-else>
      <div class="row">
        <input v-model="query" type="search" placeholder="Search contacts by name or email…"
               @focus="open = true" @keydown.enter.prevent />
        <button v-if="changing" type="button" class="link" @click="cancelChange">Cancel</button>
      </div>
      <ul v-if="open && query.trim() && searched" class="picker-results">
        <li v-for="c in results" :key="c.id">
          <button type="button" class="link" @click="pick(c)">{{ c.name }}</button>
          <span v-if="c.email" class="muted small">{{ c.email }}</span>
        </li>
        <li v-if="!results.length" class="between">
          <span class="muted">No contacts match “{{ searched.trim() }}”.</span>
          <button type="button" @click="startCreate">Create new contact</button>
        </li>
        <li v-else>
          <button type="button" class="link small" @click="startCreate">+ Not listed? Create a new contact</button>
        </li>
      </ul>
    </template>

    <Modal v-model:open="creating" title="New contact">
      <form class="stack" @submit.prevent="create">
        <label>Name <input v-model="newName" required autofocus /></label>
        <label>Email <input v-model="newEmail" type="email" placeholder="Optional, needed for public notes" /></label>
        <p v-if="error" class="error small">{{ error }}</p>
        <div class="row">
          <button>Create and select</button>
          <button type="button" class="link" @click="creating = false">Cancel</button>
        </div>
      </form>
    </Modal>
  </div>
</template>
