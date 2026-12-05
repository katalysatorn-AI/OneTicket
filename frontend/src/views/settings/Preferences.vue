<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'
import { getPref, setPref } from '../../prefs'
import { ACCENTS, normalizeHex } from '../../theme'

const THEMES = [
  { value: 'auto', label: 'Auto (match my system)' },
  { value: 'light', label: 'Light' },
  { value: 'dark', label: 'Dark' },
]
const error = ref('')
// Home queue: what the logo and the base URL open.
const queues = ref([])
onMounted(async () => (queues.value = await api.queues().catch(() => [])))
// The hex field is edited locally and saved on change, when it's valid.
const customText = ref(getPref('accent.custom'))

async function save(key, value) {
  error.value = ''
  try {
    await setPref(key, value)
  } catch (e) {
    error.value = `Couldn't save: ${e.message}`
  }
}

// Saves a custom colour (from the picker or the hex field) and selects it.
async function saveCustom(input) {
  const hex = normalizeHex(input)
  if (!hex) {
    error.value = `"${input}" isn't a colour: use a hex code like #2f6fde or #26d.`
    return
  }
  customText.value = hex
  await save('accent.custom', hex)
  if (!error.value) await save('accent', 'custom')
}
</script>

<template>
  <div class="card stack">
    <h2>Preferences</h2>
    <p class="muted small">Saved to your account, so they follow you to any browser. Changes apply straight away.</p>
    <fieldset class="stack plain">
      <legend>Theme</legend>
      <label v-for="t in THEMES" :key="t.value" class="inline">
        <input type="radio" name="theme" :value="t.value" :checked="getPref('theme') === t.value" @change="save('theme', t.value)" />
        {{ t.label }}
      </label>
    </fieldset>
    <fieldset class="stack plain">
      <legend>Accent colour</legend>
      <label v-for="a in ACCENTS" :key="a.value" class="inline">
        <input type="radio" name="accent" :value="a.value" :checked="getPref('accent') === a.value" @change="save('accent', a.value)" />
        <span class="swatch" :data-accent="a.value"></span>
        {{ a.label }}
      </label>
      <div class="row">
        <label class="inline">
          <input type="radio" name="accent" value="custom" :checked="getPref('accent') === 'custom'" @change="saveCustom(customText)" />
          Custom
        </label>
        <input type="color" aria-label="Pick a custom colour" :value="normalizeHex(customText) || getPref('accent.custom')" @change="saveCustom($event.target.value)" />
        <input v-model="customText" class="mono hex" aria-label="Custom colour hex code" placeholder="#2f6fde" maxlength="7" @change="saveCustom(customText)" />
      </div>
    </fieldset>
    <fieldset class="stack plain">
      <legend>Home</legend>
      <label>
        Home queue
        <select :value="getPref('home.queue') ?? ''" @change="save('home.queue', $event.target.value ? Number($event.target.value) : null)">
          <option value="">All tickets</option>
          <option v-for="q in queues" :key="q.id" :value="q.id">{{ q.name }}</option>
        </select>
        <span class="hint">What the logo and the site's address open. Queues are made beside the ticket list.</span>
      </label>
    </fieldset>
    <fieldset class="stack plain">
      <legend>Email</legend>
      <label class="inline">
        <input type="checkbox" :checked="getPref('email.assigned')" @change="save('email.assigned', $event.target.checked)" />
        Email me when a ticket is assigned to me
        <span class="hint">(not when I assign it to myself; needs an email address on my profile)</span>
      </label>
    </fieldset>
    <p v-if="error" class="error">{{ error }}</p>
  </div>
</template>
