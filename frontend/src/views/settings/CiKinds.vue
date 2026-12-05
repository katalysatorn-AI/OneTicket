<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'

// The kinds a CI can be (Service, Server, Laptop, ...). Admin-managed; a
// kind still used by CIs can be renamed but not deleted.
const kinds = ref([])
const name = ref('')
const editing = ref(null) // { id, name }
const error = ref('')

async function load() {
  kinds.value = await api.ciKinds()
}
onMounted(load)

async function run(fn) {
  error.value = ''
  try {
    await fn()
    await load()
  } catch (e) {
    error.value = e.message
  }
}

const create = () => run(async () => {
  await api.createCiKind(name.value)
  name.value = ''
})
const save = () => run(async () => {
  await api.renameCiKind(editing.value.id, editing.value.name)
  editing.value = null
})
const remove = (k) => confirm(`Delete the kind ${k.name}?`) && run(() => api.deleteCiKind(k.id))
</script>

<template>
  <h2>Configuration Items</h2>
  <p class="muted small">What a <RouterLink to="/cis">Configuration Item</RouterLink> can be. A kind used by Configuration Items can be renamed, but not deleted until those Configuration Items have another kind.</p>
  <form class="row card" @submit.prevent="create">
    <input v-model="name" placeholder="New kind, e.g. Database" required maxlength="100" />
    <button>Add kind</button>
  </form>
  <p v-if="error" class="error">{{ error }}</p>
  <div class="table-wrap">
  <table class="tickets">
    <thead><tr><th>Kind</th><th>Configuration Items</th><th></th></tr></thead>
    <tbody>
      <tr v-for="k in kinds" :key="k.id">
        <template v-if="editing?.id === k.id">
          <td><input v-model="editing.name" required maxlength="100" /></td>
          <td>{{ k.ci_count || '' }}</td>
          <td class="actions">
            <button @click="save">Save</button>
            <button class="link" @click="editing = null">Cancel</button>
          </td>
        </template>
        <template v-else>
          <td>{{ k.name }}</td>
          <td>{{ k.ci_count || '' }}</td>
          <td class="actions">
            <button class="link" @click="editing = { id: k.id, name: k.name }">Rename</button>
            <button class="link danger-text" :disabled="k.ci_count > 0" @click="remove(k)">Delete</button>
          </td>
        </template>
      </tr>
      <tr v-if="!kinds.length"><td colspan="3" class="muted">No kinds yet.</td></tr>
    </tbody>
  </table>
  </div>
</template>
