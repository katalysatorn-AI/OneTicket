<script setup>
import { ref, watch, onMounted } from 'vue'
import { api } from '../api'
import { session } from '../session'
import CiPicker from './CiPicker.vue'

// On a "Create a CI for <service>" task ticket (opened when a webhook reports
// a service with no CI as down): create the CI, or link an existing one, in
// place. That links the webhook service to the CI, adds it to the service's
// open outage ticket and resolves this task. Admins can say "no CI" instead.
const props = defineProps({ ticketId: { type: String, required: true }, updatedAt: { type: String, default: '' } })
const emit = defineEmits(['done'])

const task = ref(null)
const mode = ref('create')
const kinds = ref([])
const groups = ref([])
const form = ref({ name: '', kind_id: '', owner_group_id: '', description: '' })
const existing = ref(null)
const busy = ref(false)
const error = ref('')

async function load() {
  task.value = await api.ciTask(props.ticketId).catch(() => null)
  if (task.value && !form.value.name) form.value.name = task.value.service
}
watch(() => [props.ticketId, props.updatedAt], load, { immediate: true })
onMounted(async () => {
  ;[kinds.value, groups.value] = await Promise.all([api.ciKinds().catch(() => []), api.groups().catch(() => [])])
})

async function settle(ciId) {
  error.value = ''
  busy.value = true
  try {
    task.value = await api.doCiTask(props.ticketId, ciId)
    emit('done')
  } catch (e) {
    error.value = e.message
  } finally {
    busy.value = false
  }
}

async function create() {
  error.value = ''
  busy.value = true
  let ci
  try {
    ci = await api.createCi({
      name: form.value.name,
      kind_id: form.value.kind_id || null,
      status: 'active',
      parent_id: null,
      owner_group_id: form.value.owner_group_id || null,
      contact_id: null,
      description: form.value.description,
      attributes: [],
    })
  } catch (e) {
    error.value = e.message
    busy.value = false
    return
  }
  await settle(ci.id)
}

function noCi() {
  if (confirm(`Give ${task.value.service} no Configuration Item? Its outage tickets won't name one, and no Configuration Item task is opened for it again.`))
    settle(null)
}
</script>

<template>
  <div v-if="task" class="card stack ci-task">
    <h2 class="card-title">Configuration Item for this service</h2>
    <p class="muted small">
      The webhook <strong>{{ task.webhook }}</strong> reports on the service <strong>{{ task.service }}</strong>
      (now {{ task.state }}<template v-if="task.outage_ticket">, outage ticket
      <RouterLink :to="`/tickets/${task.outage_ticket}`" class="mono">{{ task.outage_ticket }}</RouterLink></template>).
    </p>

    <p v-if="task.ci" class="notice">
      Linked to <RouterLink :to="`/cis/${task.ci}`" class="mono">{{ task.ci }}</RouterLink> {{ task.ci_name }}.
      Its outage tickets name this Configuration Item.
    </p>
    <p v-else-if="task.ci_source === 'manual'" class="notice">An admin chose no Configuration Item for this service.</p>

    <template v-else>
      <div class="row">
        <label class="inline"><input v-model="mode" type="radio" value="create" /> Create a new Configuration Item</label>
        <label class="inline"><input v-model="mode" type="radio" value="link" /> Link an existing Configuration Item</label>
      </div>

      <form v-if="mode === 'create'" class="stack" @submit.prevent="create">
        <div class="grid2">
          <label>Name <input v-model="form.name" required maxlength="200" /></label>
          <label>Kind
            <select v-model="form.kind_id">
              <option value="">None</option>
              <option v-for="k in kinds" :key="k.id" :value="k.id">{{ k.name }}</option>
            </select>
          </label>
          <label>Owner group
            <select v-model="form.owner_group_id">
              <option value="">None</option>
              <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
            </select>
            <span class="hint">Its members can edit the Configuration Item.<template v-if="!session.user?.is_admin"> Pick a group you are in.</template></span>
          </label>
        </div>
        <label>Description <textarea v-model="form.description" rows="2" placeholder="Optional (markdown)" /></label>
        <div class="row"><button :disabled="busy">Create Configuration Item and link it</button></div>
      </form>

      <div v-else class="stack">
        <CiPicker v-model="existing" hide-retired />
        <div class="row"><button :disabled="busy || !existing" @click="settle(existing.id)">Link Configuration Item</button></div>
      </div>

      <p class="muted small">
        Either way the service is linked to the Configuration Item, the Configuration Item is added to its open outage ticket, and this task is resolved.
        <template v-if="session.user?.is_admin">
          If the service shouldn't have a Configuration Item, <button class="link" :disabled="busy" @click="noCi">choose no Configuration Item</button>.
        </template>
      </p>
    </template>
    <p v-if="error" class="error small">{{ error }}</p>
  </div>
</template>
