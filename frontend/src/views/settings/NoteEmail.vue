<script setup>
import { ref, computed, onMounted } from 'vue'
import { api } from '../../api'

// The greeting and signature wrapped around public notes when they are
// emailed to a ticket's contact.
const form = ref(null)
const msg = ref('')
const error = ref('')

onMounted(async () => (form.value = await api.noteEmail()))

async function save() {
  msg.value = error.value = ''
  try {
    form.value = await api.updateNoteEmail(form.value)
    msg.value = 'Saved.'
  } catch (e) {
    error.value = e.message
  }
}

const preview = computed(() =>
  form.value &&
  `${form.value.greeting.replaceAll('{name}', 'Alex Example')}\n\n` +
  `Thanks for your patience. We've reset your password; you can sign in again now.\n\n` +
  `${form.value.signature}\n\n--\nReference: TICK00042`)
</script>

<template>
  <h2>Public note email</h2>
  <p class="muted small">
    When a resolver adds a <strong>public note</strong> to a ticket, it is emailed to the ticket's contact,
    between this greeting and signature. Email is sent through the <RouterLink to="/settings/email">SMTP</RouterLink> settings.
  </p>
  <form v-if="form" class="card stack" @submit.prevent="save">
    <label>Greeting
      <input v-model="form.greeting" placeholder="Hello {name}," />
      <span class="hint"><code>{name}</code> is replaced with the contacts' names (“Ann and Bob” when a ticket has two).</span>
    </label>
    <label>Signature <textarea v-model="form.signature" rows="4" /></label>
    <div class="row">
      <button>Save</button>
      <span v-if="msg" class="ok">{{ msg }}</span>
      <span v-if="error" class="error">{{ error }}</span>
    </div>
  </form>
  <template v-if="form">
    <h3>Preview</h3>
    <div class="card"><p class="description" style="margin:0">{{ preview }}</p></div>
  </template>
</template>
