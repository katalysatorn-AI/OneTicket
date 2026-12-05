<script setup>
import { ref, watch } from 'vue'
import { api } from '../api'
import { session } from '../session'

// Contacts are the people tickets are about (affected user / caller).
// They are not users and can't sign in.
const contacts = ref([])
const search = ref('')
const name = ref('')
const email = ref('')
const error = ref('')
const editing = ref(null) // { id, name, email } while a row is being edited

let timer
async function load() {
  try {
    contacts.value = await api.contacts(search.value)
  } catch (e) {
    error.value = e.message
  }
}
watch(search, () => {
  clearTimeout(timer)
  timer = setTimeout(load, 200)
}, { immediate: true })

async function create() {
  error.value = ''
  try {
    await api.createContact({ name: name.value, email: email.value })
    name.value = email.value = ''
    load()
  } catch (e) {
    error.value = e.message
  }
}

async function save() {
  error.value = ''
  try {
    await api.updateContact(editing.value.id, { name: editing.value.name, email: editing.value.email })
    editing.value = null
    load()
  } catch (e) {
    error.value = e.message
  }
}

async function remove(c) {
  const used = c.ticket_count ? ` It will be cleared from ${c.ticket_count} ticket(s).` : ''
  if (!confirm(`Delete ${c.name}?${used}`)) return
  error.value = ''
  try {
    await api.deleteContact(c.id)
    load()
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <h1>Contacts</h1>
  <p class="muted small">People who can be added to a ticket as the affected user / caller. Contacts can't sign in.</p>

  <form class="row card" @submit.prevent="create">
    <input v-model="name" placeholder="Name" required />
    <input v-model="email" type="email" placeholder="Email (optional)" />
    <button>Add contact</button>
  </form>

  <div class="row filters">
    <input v-model="search" type="search" placeholder="Search by name or email…" />
  </div>
  <p v-if="error" class="error">{{ error }}</p>

  <div class="table-wrap">
  <table class="tickets">
    <thead><tr><th>Name</th><th>Email</th><th>Tickets</th><th></th></tr></thead>
    <tbody>
      <tr v-for="c in contacts" :key="c.id">
        <template v-if="editing?.id === c.id">
          <td><input v-model="editing.name" required /></td>
          <td><input v-model="editing.email" type="email" /></td>
          <td>{{ c.ticket_count }}</td>
          <td class="actions">
            <button @click="save">Save</button>
            <button class="link" @click="editing = null">Cancel</button>
          </td>
        </template>
        <template v-else>
          <td>{{ c.name }} <span v-if="c.user_id" class="badge" title="This contact is a user's own: change the user to change it">user</span></td>
          <td>{{ c.email || '—' }}</td>
          <td>{{ c.ticket_count || '' }}</td>
          <td class="actions">
            <template v-if="!c.user_id">
              <button class="link" @click="editing = { id: c.id, name: c.name, email: c.email || '' }">Edit</button>
              <button v-if="session.user?.is_admin" class="link danger-text" @click="remove(c)">Delete</button>
            </template>
          </td>
        </template>
      </tr>
      <tr v-if="!contacts.length"><td colspan="4" class="muted">{{ search ? 'No matching contacts.' : 'No contacts yet.' }}</td></tr>
    </tbody>
  </table>
  </div>
</template>
