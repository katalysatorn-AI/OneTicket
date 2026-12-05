<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'
import { session } from '../../session'
import { PLACEHOLDERS } from '../../canned'

// Saved note texts. Everyone has their own; admins also manage shared ones.
const items = ref([])
const editing = ref(null) // { id?, name, body, shared }
const error = ref('')

async function load() {
  items.value = await api.cannedResponses()
}
onMounted(load)

const canEdit = (c) => !c.shared || session.user?.is_admin

async function save() {
  error.value = ''
  try {
    const { id, name, body, shared } = editing.value
    if (id) await api.updateCannedResponse(id, { name, body })
    else await api.createCannedResponse({ name, body, shared })
    editing.value = null
    await load()
  } catch (e) {
    error.value = e.message
  }
}
async function remove(c) {
  if (!confirm(`Delete ${c.name}?`)) return
  await api.deleteCannedResponse(c.id)
  await load()
}
</script>

<template>
  <h2>Canned responses</h2>
  <p class="muted small">
    Saved texts to insert into a ticket note with <strong>Insert response</strong>. Yours are only for you;
    shared ones are for everyone and only administrators change them.
  </p>
  <p class="muted small">
    Placeholders:
    <template v-for="(label, key, i) in PLACEHOLDERS" :key="key"><code v-text="`{${key}}`" /> {{ label }}<template v-if="i < Object.keys(PLACEHOLDERS).length - 1">, </template></template>.
  </p>
  <button v-if="!editing" @click="editing = { name: '', body: '', shared: false }">New response</button>
  <form v-if="editing" class="card stack" @submit.prevent="save">
    <label>Name <input v-model="editing.name" required maxlength="100" placeholder="e.g. Asking for a screenshot" /></label>
    <label>Text <textarea v-model="editing.body" rows="6" required maxlength="20000" placeholder="Hi {contact}, could you send a screenshot of the error?" /></label>
    <label v-if="!editing.id && session.user?.is_admin" class="inline"><input v-model="editing.shared" type="checkbox" /> Shared with everyone</label>
    <div class="row">
      <button>Save</button>
      <button type="button" class="link" @click="editing = null">Cancel</button>
    </div>
    <p v-if="error" class="error">{{ error }}</p>
  </form>
  <div class="table-wrap">
    <table class="tickets">
      <thead><tr><th>Name</th><th>Text</th><th></th><th></th></tr></thead>
      <tbody>
        <tr v-for="c in items" :key="c.id">
          <td>{{ c.name }}</td>
          <td class="muted small canned-preview">{{ c.body }}</td>
          <td><span v-if="c.shared" class="badge">shared</span></td>
          <td class="actions">
            <template v-if="canEdit(c)">
              <button class="link" @click="editing = { id: c.id, name: c.name, body: c.body, shared: c.shared }">Edit</button>
              <button class="link danger-text" @click="remove(c)">Delete</button>
            </template>
          </td>
        </tr>
        <tr v-if="!items.length"><td colspan="4" class="muted">No canned responses yet.</td></tr>
      </tbody>
    </table>
  </div>
</template>
