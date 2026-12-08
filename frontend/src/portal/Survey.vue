<script setup>
import { ref, onMounted } from 'vue'
import { portalApi } from './api'

// A satisfaction survey from an emailed link (backend satisfaction.rs). No
// sign-in: the link only reaches this survey, and the answer can be changed
// until the link expires.
const props = defineProps({ token: { type: String, required: true } })
const survey = ref(null)
const rating = ref(0)
const comment = ref('')
const error = ref('')
const saveError = ref('')
const saving = ref(false)
const saved = ref(false)
const LABELS = ['', 'Very unhappy', 'Unhappy', 'Okay', 'Happy', 'Very happy']

onMounted(async () => {
  try {
    survey.value = await portalApi.survey(props.token)
    rating.value = survey.value.rating ?? 0
    comment.value = survey.value.comment ?? ''
    saved.value = survey.value.rating != null
  } catch (e) {
    error.value = e.status === 404 ? 'This survey link has expired or is not valid.' : e.message
  }
})

function pick(n) {
  rating.value = n
  saved.value = false
}

async function save() {
  saveError.value = ''
  saving.value = true
  try {
    survey.value = await portalApi.answerSurvey(props.token, rating.value, comment.value)
    saved.value = true
  } catch (e) {
    saveError.value = e.status === 404 ? 'This survey link has expired.' : e.message
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <main class="portal-main stack">
    <p v-if="error" class="card">{{ error }}</p>
    <form v-else-if="survey" class="card stack" @submit.prevent="save">
      <h1>How did we do?</h1>
      <p class="muted small">{{ survey.ticket }} · {{ survey.title }}</p>
      <p>How happy are you with the help you got?</p>
      <div class="row survey-stars" role="radiogroup" aria-label="Rating from 1 to 5">
        <button
          v-for="n in 5"
          :key="n"
          type="button"
          role="radio"
          :aria-checked="rating === n"
          :aria-label="`${n}: ${LABELS[n]}`"
          :title="LABELS[n]"
          :class="['star', { on: n <= rating }]"
          @click="pick(n)"
        >★</button>
        <span v-if="rating" class="muted">{{ LABELS[rating] }}</span>
      </div>
      <label>Comment <span class="muted small">(optional)</span>
        <textarea v-model="comment" rows="4" maxlength="2000" placeholder="What went well, or what could we do better?" @input="saved = false" />
      </label>
      <div class="row">
        <button :disabled="saving || !rating">{{ saving ? 'Sending…' : survey.rating != null ? 'Update answer' : 'Send' }}</button>
        <span v-if="saved" class="ok">Thank you for your answer. You can change it until {{ new Date(survey.expires_at).toLocaleDateString() }}.</span>
      </div>
      <p v-if="saveError" class="error small">{{ saveError }}</p>
    </form>
    <p v-else class="muted">Opening the survey…</p>
  </main>
</template>
