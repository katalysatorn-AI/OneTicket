<script setup>
import { ref, onMounted, defineAsyncComponent } from 'vue'
import { api } from '../api'
import ContactsPicker from './ContactsPicker.vue'
// CodeMirror is large, so the editor loads only when a page shows it.
const MarkdownEditor = defineAsyncComponent(() => import('./MarkdownEditor.vue'))

// The fields every new ticket starts with. Emits `submit` with
// { title, description, contact_ids, assignment_group_id }; the page decides
// where it goes (top-level, child or parent).
const props = defineProps({
  contacts: { type: Array, default: () => [] }, // pre-selected contacts
  submitLabel: { type: String, default: 'Create' },
  error: String,
})
const emit = defineEmits(['submit'])

const title = ref('')
const description = ref('')
const contacts = ref([...props.contacts])
const group = ref('')
const groups = ref([])
onMounted(async () => {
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
    assignment_group_id: group.value || null,
  })
}
</script>

<template>
  <form class="stack" @submit.prevent="submit">
    <label>Short description <input v-model="title" required maxlength="200" /></label>
    <div class="field"><span>Long description</span><MarkdownEditor v-model="description" :rows="5" /></div>
    <div class="field"><span>Contacts (affected users / callers)</span><ContactsPicker v-model="contacts" /></div>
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
