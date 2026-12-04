<script setup>
import { ref, defineAsyncComponent } from 'vue'
import ContactPicker from './ContactPicker.vue'
// CodeMirror is large, so the editor loads only when a page shows it.
const MarkdownEditor = defineAsyncComponent(() => import('./MarkdownEditor.vue'))

// The fields every new ticket starts with. Emits `submit` with
// { title, description, contact_id }; the page decides where it goes
// (top-level, child or parent).
const props = defineProps({
  contact: { type: Object, default: null }, // pre-selected contact
  submitLabel: { type: String, default: 'Create' },
  error: String,
})
const emit = defineEmits(['submit'])

const title = ref('')
const description = ref('')
const contact = ref(props.contact)

function submit() {
  emit('submit', { title: title.value, description: description.value, contact_id: contact.value?.id ?? null })
}
</script>

<template>
  <form class="stack" @submit.prevent="submit">
    <label>Short description <input v-model="title" required maxlength="200" /></label>
    <div class="field"><span>Long description</span><MarkdownEditor v-model="description" :rows="5" /></div>
    <div class="field"><span>Contact (affected user / caller)</span><ContactPicker v-model="contact" /></div>
    <p v-if="error" class="error small">{{ error }}</p>
    <div><button>{{ submitLabel }}</button></div>
  </form>
</template>
