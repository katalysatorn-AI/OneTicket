<script setup>
// One knowledge base article: read, or edit (also for a new one).
import { ref, computed, watch } from 'vue'
import { useRouter } from 'vue-router'
import { api } from '../../api'
import { session } from '../../session'
import { renderMarkdown } from '../../markdown'
import MarkdownEditor from '../../components/MarkdownEditor.vue'

const props = defineProps({ id: { type: String, required: true } })
const router = useRouter()
const article = ref(null)
const form = ref(null)
const error = ref('')
const saving = ref(false)
const categories = ref([])
const isNew = computed(() => props.id === 'new')

function startEdit() {
  const a = article.value
  form.value = {
    title: a?.title ?? '',
    body: a?.body ?? '',
    category: a?.category ?? '',
    status: a?.status ?? 'draft',
    audience: a?.audience ?? 'public',
  }
  api.kbCategories().then((c) => (categories.value = c)).catch(() => {})
}

watch(
  () => props.id,
  async (id) => {
    error.value = ''
    article.value = form.value = null
    if (id === 'new') return startEdit()
    try {
      article.value = await api.kbArticle(id)
    } catch (e) {
      error.value = e.status === 404 ? "This article doesn't exist." : e.message
    }
  },
  { immediate: true },
)

async function save() {
  error.value = ''
  saving.value = true
  try {
    const a = isNew.value ? await api.createKbArticle(form.value) : await api.updateKbArticle(props.id, form.value)
    form.value = null
    if (isNew.value) router.replace(`/kb/${a.id}`)
    else article.value = a
  } catch (e) {
    error.value = e.message
  } finally {
    saving.value = false
  }
}

function cancel() {
  if (isNew.value) router.push('/kb')
  else form.value = null
}

async function remove() {
  if (!confirm(`Delete ${article.value.id} “${article.value.title}”?`)) return
  await api.deleteKbArticle(props.id)
  router.push('/kb')
}

const canDelete = computed(() => article.value && (session.user?.is_admin || article.value.created_by_id === session.user?.id))
const when = (iso) => new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
</script>

<template>
  <div class="stack">
    <RouterLink to="/kb" class="small">← Knowledge base</RouterLink>
    <p v-if="error && !form" class="error">{{ error }}</p>

    <form v-if="form" class="card stack" @submit.prevent="save">
      <h1 class="card-title">{{ isNew ? 'New article' : `Edit ${article.id}` }}</h1>
      <label>Title <input v-model="form.title" required maxlength="200" placeholder="How to reset your VPN client" /></label>
      <label>Category
        <input v-model="form.category" maxlength="60" list="kb-categories" placeholder="e.g. Network" />
        <datalist id="kb-categories"><option v-for="c in categories" :key="c" :value="c" /></datalist>
      </label>
      <div class="field"><span>Text</span><MarkdownEditor v-model="form.body" :rows="14" no-images="Articles can't hold images yet: describe the steps in words, or link to a page." placeholder="Steps, screenshots described in words, links…" /></div>
      <div class="grid2">
        <label>Status
          <select v-model="form.status">
            <option value="draft">Draft (staff only)</option>
            <option value="published">Published</option>
          </select>
        </label>
        <label>Who can read it
          <select v-model="form.audience">
            <option value="public">Everyone, also on the service portal</option>
            <option value="internal">Staff only</option>
          </select>
        </label>
      </div>
      <div class="row">
        <button :disabled="saving">{{ saving ? 'Saving…' : 'Save' }}</button>
        <button type="button" class="secondary" @click="cancel">Cancel</button>
        <span v-if="error" class="error">{{ error }}</span>
      </div>
    </form>

    <article v-else-if="article" class="card stack">
      <div class="row between">
        <h1 class="card-title"><span class="mono muted">{{ article.id }}</span> {{ article.title }}</h1>
        <div class="row">
          <button type="button" class="secondary small" @click="startEdit">Edit</button>
          <button v-if="canDelete" type="button" class="secondary small" @click="remove">Delete</button>
        </div>
      </div>
      <p class="muted small">
        <span v-if="article.status === 'draft'" class="badge blocked">Draft</span>
        <span v-if="article.audience === 'internal'" class="badge">Staff only</span>
        <template v-if="article.category"> {{ article.category }} ·</template>
        Updated {{ when(article.updated_at) }}<template v-if="article.updated_by"> by {{ article.updated_by }}</template>
      </p>
      <div class="markdown" v-html="renderMarkdown(article.body)" />
    </article>
  </div>
</template>
