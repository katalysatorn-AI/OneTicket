<script setup>
import { ref, computed, watch, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { api, displayName, sourceLabel } from '../../api'

const props = defineProps({ id: String })
const router = useRouter()
const group = ref(null)
const users = ref([])
const providers = ref([])
const form = ref({ name: '', description: '', grants_admin: false, grants_tokens: false, is_assignment: false, auto_assign: 'off' })
const toAdd = ref('')
const mapping = ref({ provider_id: '', oidc_group: '' })
const msg = ref('')
const error = ref('')

function show(g) {
  group.value = g
  form.value = {
    name: g.name,
    description: g.description,
    grants_admin: g.grants_admin,
    grants_tokens: g.grants_tokens,
    is_assignment: g.is_assignment,
    auto_assign: g.auto_assign,
  }
}
watch(() => props.id, async () => show(await api.group(props.id)), { immediate: true })
onMounted(async () => {
  users.value = await api.users()
  providers.value = await api.oidcProviders().catch(() => [])
  if (providers.value.length === 1) mapping.value.provider_id = providers.value[0].id
})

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
const addMapping = () => run(async () => {
  show(await api.addMapping(props.id, { provider_id: Number(mapping.value.provider_id), oidc_group: mapping.value.oidc_group }))
  mapping.value.oidc_group = ''
})
const removeMapping = (m) => run(async () => show(await api.removeMapping(props.id, m.id)))
async function destroy() {
  if (!confirm(`Delete group "${group.value.name}"? Members are not deleted.`)) return
  await run(async () => { await api.deleteGroup(props.id); router.push('/settings/groups') })
}
</script>

<template>
  <template v-if="group">
    <p><RouterLink to="/settings/groups">← Groups</RouterLink></p>
    <p v-if="error" class="error">{{ error }}</p>
    <div class="card stack">
      <form class="stack" @submit.prevent="save">
        <div class="grid2">
          <label>Name <input v-model="form.name" required /></label>
          <label>Description <input v-model="form.description" /></label>
        </div>
        <label class="inline">
          <input type="checkbox" v-model="form.grants_admin" :disabled="group.is_system" />
          Members are administrators
          <span v-if="group.is_system" class="hint">(always on for the built-in Administrators group)</span>
        </label>
        <label class="inline">
          <input type="checkbox" v-model="form.grants_tokens" :disabled="form.grants_admin" />
          Members can create API tokens
          <span class="hint">(personal tokens for scripts; administrators always can)</span>
        </label>
        <label class="inline">
          <input type="checkbox" v-model="form.is_assignment" />
          Assignment group
          <span class="hint">(tickets can be assigned to this group, and then to one of its members)</span>
        </label>
        <label v-if="form.is_assignment">Auto-assign
          <select v-model="form.auto_assign">
            <option value="off">Off: tickets wait in the group</option>
            <option value="round_robin">Round robin: members take turns</option>
            <option value="least_busy">Fewest open tickets: whoever has the least on</option>
          </select>
          <span class="hint">
            When a ticket is given this group and no assignee (including tickets from health checks and webhooks), it is
            assigned to an active member straight away. Choosing “no assignee” on a ticket keeps it unassigned.
          </span>
        </label>
        <div class="row">
          <button>Save</button>
          <button v-if="!group.is_system" type="button" class="danger" @click="destroy">Delete group</button>
          <span v-if="msg" class="ok">{{ msg }}</span>
        </div>
      </form>
    </div>

    <div class="card stack">
      <h2>OIDC mappings</h2>
      <p class="muted small">
        Anyone who signs in through the provider with one of these OIDC groups or roles is added to
        <strong>{{ group.name }}</strong>, and removed again if they lose it. People you add by hand are never removed by this.
      </p>
      <ul class="children">
        <li v-for="m in group.oidc_mappings" :key="m.id">
          {{ m.provider_name }} <span class="muted">group</span> <span class="mono">{{ m.oidc_group }}</span>
          <button class="link" style="margin-left:auto" @click="removeMapping(m)">Remove</button>
        </li>
        <li v-if="!group.oidc_mappings.length" class="muted">No mappings.</li>
      </ul>
      <form v-if="providers.length" class="row" @submit.prevent="addMapping">
        <select v-model="mapping.provider_id" required>
          <option value="" disabled>OIDC provider…</option>
          <option v-for="p in providers" :key="p.id" :value="p.id">{{ p.name }}</option>
        </select>
        <input v-model="mapping.oidc_group" placeholder="OIDC group or role, e.g. oneticket-admins" required />
        <button>Add mapping</button>
      </form>
      <p v-else class="muted small">Add an OIDC provider under <RouterLink to="/settings/oidc">OIDC providers</RouterLink> first.</p>
    </div>

    <div class="card stack">
      <h2>Members ({{ group.members.length }})</h2>
      <ul class="children">
        <li v-for="m in group.members" :key="m.id">
          <RouterLink :to="`/settings/users/${m.id}`" class="mono">{{ m.username }}</RouterLink>
          {{ displayName(m) }}<span v-if="m.job_title" class="muted small">· {{ m.job_title }}</span>
          <span class="muted small">{{ sourceLabel(m.source, providers) }}</span>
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
