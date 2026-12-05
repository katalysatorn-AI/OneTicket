<script setup>
// The knowledge base for staff (backend kb.rs): a folder tree beside the
// folder or article that's open (child routes KbFolder and KbArticle).
import { ref, computed, provide, watch } from 'vue'
import { useRoute } from 'vue-router'
import { api } from '../../api'
import { buildTree, folderTrail } from '../../kb'
import KbTree from '../../components/KbTree.vue'

const route = useRoute()
const data = ref(null)
const error = ref('')
const open = ref(new Set(JSON.parse(localStorage.getItem('kb-open') || '[]')))

async function reload() {
  try {
    data.value = await api.kbTree()
    error.value = ''
  } catch (e) {
    error.value = e.message
  }
}
reload()
// Child views reload the tree after a change, and read the folders.
provide('kb', { reload, data })

const tree = computed(() => data.value && buildTree(data.value.folders, data.value.articles))
const activeFolder = computed(() => {
  if (route.query.folder) return Number(route.query.folder)
  return data.value?.articles.find((a) => a.id === route.params.id)?.folder_id ?? null
})

function save() {
  localStorage.setItem('kb-open', JSON.stringify([...open.value]))
}
function toggle(id) {
  open.value.has(id) ? open.value.delete(id) : open.value.add(id)
  save()
}
// Open the tree down to whatever is shown.
watch([activeFolder, data], () => {
  if (!data.value || activeFolder.value == null) return
  for (const id of folderTrail(data.value.folders, activeFolder.value)) open.value.add(id)
  save()
}, { immediate: true })
</script>

<template>
  <div class="kb-layout">
    <aside class="kb-side card">
      <RouterLink to="/kb" class="kb-home"><strong>Knowledge base</strong></RouterLink>
      <p v-if="error" class="error small">{{ error }}</p>
      <KbTree v-else-if="tree" :node="tree" :open="open" :active="route.params.id ?? null" :active-folder="activeFolder"
              folder-links show-status @toggle="toggle" />
    </aside>
    <main class="kb-main">
      <RouterView :key="route.params.id ?? 'folder'" />
    </main>
  </div>
</template>
