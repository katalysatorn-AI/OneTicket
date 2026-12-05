<script setup>
import { ref, computed, onMounted } from 'vue'
import { portalApi } from './api'
import { GENERAL, byCategory, matches } from './forms'

const forms = ref(null)
const q = ref('')
const error = ref('')

onMounted(async () => {
  try {
    forms.value = await portalApi.forms()
  } catch (e) {
    error.value = e.message
  }
})

const groups = computed(() => byCategory((forms.value || []).filter((f) => matches(f, q.value))))
</script>

<template>
  <div class="stack">
    <div class="row between">
      <h1>How can we help?</h1>
      <input v-model="q" type="search" placeholder="Search requests…" aria-label="Search requests" class="portal-search" />
    </div>
    <p v-if="error" class="error">{{ error }}</p>
    <p v-else-if="!forms" class="muted">Loading…</p>
    <template v-else>
      <section v-for="g in groups" :key="g.category" class="stack">
        <h2 v-if="g.category" class="portal-category">{{ g.category }}</h2>
        <div class="portal-grid">
          <RouterLink v-for="f in g.forms" :key="f.id" :to="`/request/${f.id}`" class="card portal-card">
            <strong>{{ f.name }}</strong>
            <span v-if="f.description" class="muted small">{{ f.description }}</span>
          </RouterLink>
        </div>
      </section>
      <p v-if="!groups.length && q" class="muted">No request matches “{{ q }}”.</p>
      <h2 class="portal-category">Something else?</h2>
      <div class="portal-grid">
        <RouterLink :to="`/request/${GENERAL.id}`" class="card portal-card general">
          <strong>{{ GENERAL.name }}</strong>
          <span class="muted small">{{ GENERAL.description }}</span>
        </RouterLink>
      </div>
    </template>
  </div>
</template>
