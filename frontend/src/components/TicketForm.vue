<script setup>
import { ref, computed, onMounted, defineAsyncComponent } from 'vue'
import { api } from '../api'
import ContactsPicker from './ContactsPicker.vue'
import CisPicker from './CisPicker.vue'
import { IMPACTS, DEGRADATIONS, PRIORITIES, priorityLabel, lookup } from '../priority'
// CodeMirror is large, so the editor loads only when a page shows it.
const MarkdownEditor = defineAsyncComponent(() => import('./MarkdownEditor.vue'))

// The fields every new ticket starts with. Emits `submit` with
// { title, description, contact_ids, ci_ids, assignment_group_id, impact,
// degradation, priority? }; the page decides
// where it goes (top-level, child or parent).
const props = defineProps({
  contacts: { type: Array, default: () => [] }, // pre-selected contacts
  cis: { type: Array, default: () => [] }, // pre-selected CIs
  submitLabel: { type: String, default: 'Create' },
  error: String,
})
const emit = defineEmits(['submit'])

const title = ref('')
const description = ref('')
const contacts = ref([...props.contacts])
const cis = ref([...props.cis])
const group = ref('')
const groups = ref([])
const impact = ref('one')
const degradation = ref('minor')
// Picked by hand (suggested mode only); null: the matrix decides.
const pickedPriority = ref(null)
const prio = ref(null)
const fromMatrix = computed(() => lookup(prio.value?.matrix, impact.value, degradation.value))
const priority = computed({
  get: () => pickedPriority.value ?? fromMatrix.value,
  set: (p) => (pickedPriority.value = p === fromMatrix.value ? null : p),
})
onMounted(async () => {
  api.priority().then((s) => (prio.value = s)).catch(() => {})
  const [all, settings] = await Promise.all([api.groups().catch(() => []), api.ticketSettings().catch(() => ({}))])
  groups.value = all.filter((g) => g.is_assignment)
  // Start with the default assignment group selected (Settings > Tickets).
  const d = settings.default_assignment_group_id
  if (!group.value && groups.value.some((g) => g.id === d)) group.value = d
})

function submit() {
  emit('submit', {
    title: title.value,
    description: description.value,
    contact_ids: contacts.value.map((c) => c.id),
    ci_ids: cis.value.map((c) => c.id),
    assignment_group_id: group.value || null,
    impact: impact.value,
    degradation: degradation.value,
    ...(pickedPriority.value ? { priority: pickedPriority.value } : {}),
  })
}
</script>

<template>
  <form class="stack" @submit.prevent="submit">
    <label>Short description <input v-model="title" required maxlength="200" /></label>
    <div class="field"><span>Long description</span><MarkdownEditor v-model="description" :rows="5" /></div>
    <div class="field"><span>Contacts (affected users / callers)</span><ContactsPicker v-model="contacts" /></div>
    <div class="field"><span>Configuration Items (what the ticket is about)</span><CisPicker v-model="cis" /></div>
    <div class="row ticket-priority">
      <label>Users affected
        <select v-model="impact"><option v-for="i in IMPACTS" :key="i.value" :value="i.value">{{ i.label }}</option></select>
      </label>
      <label>Degradation
        <select v-model="degradation"><option v-for="d in DEGRADATIONS" :key="d.value" :value="d.value">{{ d.label }}</option></select>
      </label>
      <label v-if="prio?.mode === 'suggested'">Priority
        <select v-model.number="priority" :class="['prio', `p${priority}`]">
          <option v-for="p in PRIORITIES" :key="p" :value="p">{{ priorityLabel(p) }}</option>
        </select>
      </label>
      <span v-else-if="fromMatrix" class="field">Priority <span :class="['badge', 'prio', `p${fromMatrix}`]">{{ priorityLabel(fromMatrix) }}</span></span>
    </div>
    <label v-if="groups.length">Assignment group
      <select v-model="group">
        <option value="">None</option>
        <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
      </select>
    </label>
    <p v-if="error" class="error small">{{ error }}</p>
    <div><button>{{ submitLabel }}</button></div>
  </form>
</template>
