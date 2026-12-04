<script setup>
import { ref, computed, watch, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { api, displayName } from '../../api'

const props = defineProps({ id: String })
const router = useRouter()
const group = ref(null)
const users = ref([])
const form = ref({ name: '', description: '' })
const toAdd = ref('')
const msg = ref('')
const error = ref('')

function show(g) {
  group.value = g
  form.value = { name: g.name, description: g.description }
}
watch(() => props.id, async () => show(await api.group(props.id)), { immediate: true })
onMounted(async () => (users.value = await api.users()))

const candidates = computed(() => {
  const ids = new Set(group.value?.members.map((m) => m.id))
  return users.value.filter((u) => !ids.has(u.id) && u.is_active)
})

async function run(fn) {
  msg.value = error.value = ''
  try {
    return await fn()
  } catch (e) {
    error.value = e.message
  }
}
const save = () => run(async () => { show(await api.updateGroup(props.id, form.value)); msg.value = 'Saved.' })
const add = () => run(async () => { show(await api.addMember(props.id, toAdd.value)); toAdd.value = '' })
const remove = (uid) => run(async () => show(await api.removeMember(props.id, uid)))
async function destroy() {
  if (!confirm(`Delete group "${group.value.name}"? Members are not deleted.`)) return
  await run(async () => { await api.deleteGroup(props.id); router.push('/settings/groups') })
}
</script>

<template>
  <template v-if="group">
    <p><RouterLink to="/settings/groups">← Groups</RouterLink></p>
    <div class="card stack">
      <form class="stack" @submit.prevent="save">
        <div class="grid2">
          <label>Name <input v-model="form.name" required /></label>
          <label>Description <input v-model="form.description" /></label>
        </div>
        <div class="row">
          <button>Save</button>
          <button type="button" class="danger" @click="destroy">Delete group</button>
          <span v-if="msg" class="ok">{{ msg }}</span>
          <span v-if="error" class="error">{{ error }}</span>
        </div>
      </form>
    </div>

    <div class="card stack">
      <h2>Members ({{ group.members.length }})</h2>
      <ul class="children">
        <li v-for="m in group.members" :key="m.id">
          <RouterLink :to="`/settings/users/${m.id}`" class="mono">{{ m.username }}</RouterLink>
          {{ displayName(m) }}<span v-if="m.job_title" class="muted small">· {{ m.job_title }}</span>
          <button class="link" style="margin-left:auto" @click="remove(m.id)">Remove</button>
        </li>
        <li v-if="!group.members.length" class="muted">No members yet.</li>
      </ul>
      <form class="row" @submit.prevent="add">
        <select v-model="toAdd" required>
          <option value="" disabled>Add a user…</option>
          <option v-for="u in candidates" :key="u.id" :value="u.id">{{ displayName(u) }} ({{ u.username }})</option>
        </select>
        <button :disabled="!toAdd">Add</button>
      </form>
    </div>
  </template>
</template>
