<script setup>
import { ref } from 'vue'
import { getPref, setPref } from '../../prefs'
import { ACCENTS } from '../../theme'

const THEMES = [
  { value: 'auto', label: 'Auto (match my system)' },
  { value: 'light', label: 'Light' },
  { value: 'dark', label: 'Dark' },
]
const error = ref('')

async function save(key, value) {
  error.value = ''
  try {
    await setPref(key, value)
  } catch (e) {
    error.value = `Couldn't save: ${e.message}`
  }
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
