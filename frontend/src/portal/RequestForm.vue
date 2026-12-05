<script setup>
import { ref, computed, onMounted, watch } from 'vue'
import { useRouter } from 'vue-router'
import { portalApi } from './api'
import { GENERAL, emptyValues, missing } from './forms'
import { IMPACTS, DEGRADATIONS } from '../priority'
import Lookup from './Lookup.vue'

const props = defineProps({ id: { type: String, required: true } })
const router = useRouter()

const form = ref(null)
const values = ref({})
const general = ref({ title: '', description: '', impact: 'one', degradation: 'minor' })
// Help articles that match what's being typed, before anyone raises a request.
const suggestions = ref([])
let suggestTimer
watch(
  () => general.value.title,
  (t) => {
    clearTimeout(suggestTimer)
    if (t.trim().length < 3) return (suggestions.value = [])
    suggestTimer = setTimeout(async () => {
      suggestions.value = await portalApi.kbArticles(t, 3).catch(() => [])
    }, 400)
  },
)
const error = ref('')
const busy = ref(false)
const isGeneral = computed(() => props.id === GENERAL.id)

onMounted(async () => {
  if (isGeneral.value) return (form.value = GENERAL)
  try {
    form.value = (await portalApi.forms()).find((f) => String(f.id) === props.id) || null
    if (!form.value) error.value = "This request doesn't exist, or isn't open to you."
    else values.value = emptyValues(form.value)
  } catch (e) {
    error.value = e.message
  }
})

async function submit() {
  error.value = ''
  const left = isGeneral.value ? [] : missing(form.value, values.value)
  if (left.length) return (error.value = `Please fill in: ${left.join(', ')}.`)
  busy.value = true
  try {
    const t = await portalApi.raise(isGeneral.value ? general.value : { form_id: form.value.id, values: values.value })
    router.push({ path: `/tickets/${t.id}`, query: { raised: '1' } })
  } catch (e) {
    error.value = e.message
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="stack portal-form">
    <RouterLink to="/" class="small">← All requests</RouterLink>
    <p v-if="!form && error" class="error">{{ error }}</p>
    <form v-else-if="form" class="card stack" @submit.prevent="submit">
      <h1 class="card-title">{{ form.name }}</h1>
      <p v-if="form.description" class="muted">{{ form.description }}</p>
      <template v-if="isGeneral">
        <label>Short description <input v-model="general.title" required maxlength="200" placeholder="e.g. Printer on floor 2 jams" /></label>
        <div v-if="suggestions.length" class="card stack kb-suggest">
          <span class="small">These help articles might solve it straight away:</span>
          <RouterLink v-for="a in suggestions" :key="a.id" :to="`/kb/${a.id}`" target="_blank" class="small">{{ a.title }}</RouterLink>
        </div>
        <label>Details <textarea v-model="general.description" rows="6" placeholder="What happened, what you need, anything you've tried" /></label>
        <div class="row">
          <label class="grow">Who is affected?
            <select v-model="general.impact"><option v-for="i in IMPACTS" :key="i.value" :value="i.value">{{ i.label }}</option></select>
          </label>
          <label class="grow">How bad is it?
            <select v-model="general.degradation"><option v-for="d in DEGRADATIONS" :key="d.value" :value="d.value">{{ d.label }}</option></select>
          </label>
        </div>
      </template>
      <label v-for="v in form.variables" :key="v.key">
        <span>{{ v.label }}<span v-if="v.required" class="required" aria-label="required"> *</span>
          <span v-if="v.help" class="hint">{{ v.help }}</span></span>
        <input v-if="v.kind === 'text'" v-model="values[v.key]" :required="v.required" maxlength="500" />
        <textarea v-else-if="v.kind === 'textarea'" v-model="values[v.key]" :required="v.required" rows="4" />
        <input v-else-if="v.kind === 'date'" v-model="values[v.key]" type="date" :required="v.required" />
        <select v-else-if="v.kind === 'choice'" v-model="values[v.key]" :required="v.required">
          <option value="">—</option>
          <option v-for="o in v.options" :key="o" :value="o">{{ o }}</option>
        </select>
        <Lookup v-else-if="v.kind === 'user'" v-model="values[v.key]" :search="portalApi.users" placeholder="Search people…" />
        <Lookup v-else-if="v.kind === 'ci'" v-model="values[v.key]" :search="portalApi.cis" placeholder="Search systems and services…" />
      </label>
      <div class="row">
        <button :disabled="busy">Submit request</button>
        <span v-if="error" class="error">{{ error }}</span>
      </div>
    </form>
    <p v-else class="muted">Loading…</p>
  </div>
</template>
