<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'

// Picks the affected user / caller for a ticket. v-model is a contact
// object ({ id, name, email }) or null. Typing searches existing contacts;
// if nobody matches, the typed name can be saved as a new contact.
const model = defineModel({ default: null })

const query = ref('')
const results = ref([])
const open = ref(false)
const adding = ref(false)
const newEmail = ref('')
const error = ref('')
const changing = ref(false) // searching for a replacement while one is set

let timer
watch(query, (q) => {
  clearTimeout(timer)
  adding.value = false
  if (!q.trim()) {
    results.value = []
    return
  }
  timer = setTimeout(async () => {
    results.value = (await api.contacts(q).catch(() => [])).slice(0, 8)
  }, 200)
})

function pick(c) {
  model.value = { id: c.id, name: c.name, email: c.email }
  query.value = ''
  open.value = false
  changing.value = false
}

async function addNew() {
  error.value = ''
  try {
    pick(await api.createContact({ name: query.value, email: newEmail.value }))
    newEmail.value = ''
    adding.value = false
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
      <ul v-if="open && query.trim()" class="picker-results">
        <li v-for="c in results" :key="c.id">
          <button type="button" class="link" @click="pick(c)">{{ c.name }}</button>
          <span v-if="c.email" class="muted small">{{ c.email }}</span>
        </li>
        <li v-if="!adding">
          <button type="button" class="link" @click="adding = true">+ Add “{{ query.trim() }}” as a new contact</button>
        </li>
        <li v-else class="row">
          <input v-model="newEmail" type="email" placeholder="Email (optional)" @keydown.enter.prevent="addNew" />
          <button type="button" @click="addNew">Save contact</button>
          <button type="button" class="link" @click="adding = false">Cancel</button>
        </li>
        <li v-if="error" class="error small">{{ error }}</li>
      </ul>
    </template>
  </div>
</template>
