<script setup>
import { ref, onMounted, defineAsyncComponent } from 'vue'
import { api } from '../api'
import ContactPicker from './ContactPicker.vue'
// CodeMirror is large, so the editor loads only when a page shows it.
const MarkdownEditor = defineAsyncComponent(() => import('./MarkdownEditor.vue'))

// The fields every new ticket starts with. Emits `submit` with
// { title, description, contact_id, assignment_group_id }; the page decides
// where it goes (top-level, child or parent).
const props = defineProps({
  contact: { type: Object, default: null }, // pre-selected contact
  submitLabel: { type: String, default: 'Create' },
  error: String,
})
const emit = defineEmits(['submit'])

const title = ref('')
const description = ref('')
const contact = ref(props.contact)
const group = ref('')
const groups = ref([])
onMounted(async () => (groups.value = (await api.groups().catch(() => [])).filter((g) => g.is_assignment)))

function submit() {
  emit('submit', {
    title: title.value,
    description: description.value,
    contact_id: contact.value?.id ?? null,
    assignment_group_id: group.value || null,
  })
}
</script>

<template>
  <form class="stack" @submit.prevent="submit">
    <label>Short description <input v-model="title" required maxlength="200" /></label>
    <div class="field"><span>Long description</span><MarkdownEditor v-model="description" :rows="5" /></div>
    <div class="field"><span>Contact (affected user / caller)</span><ContactPicker v-model="contact" /></div>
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
