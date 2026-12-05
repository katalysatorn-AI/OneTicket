<script setup>
import { ref, watch } from 'vue'
import { portalApi } from './api'
import { renderMarkdown } from '../markdown'

const props = defineProps({ id: { type: String, required: true } })
const article = ref(null)
const error = ref('')
watch(
  () => props.id,
  async (id) => {
    article.value = null
    try {
      article.value = await portalApi.kbArticle(id)
    } catch (e) {
      error.value = e.status === 404 ? "This article doesn't exist or isn't available." : e.message
    }
  },
  { immediate: true },
)
</script>

<template>
  <div class="stack portal-form">
    <RouterLink to="/kb" class="small">← Help articles</RouterLink>
    <p v-if="error" class="error">{{ error }}</p>
    <article v-else-if="article" class="card stack">
      <h1 class="card-title">{{ article.title }}</h1>
      <p class="muted small"><template v-if="article.category">{{ article.category }} · </template>Updated {{ new Date(article.updated_at).toLocaleDateString(undefined, { dateStyle: 'medium' }) }}</p>
      <div class="markdown" v-html="renderMarkdown(article.body)" />
    </article>
    <p v-if="article" class="muted small">Still stuck? <RouterLink to="/">Raise a request</RouterLink>.</p>
  </div>
</template>
