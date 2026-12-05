<script setup>
// One level of the knowledge base tree (kb.js buildTree): folders, which
// open and close, then articles. Used by staff and the service portal.
defineOptions({ name: 'KbTree' })
const props = defineProps({
  node: { type: Object, required: true },
  base: { type: String, default: '/kb' },
  open: { type: Object, required: true }, // Set of open folder ids
  active: { type: String, default: null }, // the article shown
  activeFolder: { type: Number, default: null },
  folderLinks: { type: Boolean, default: false }, // folder names open the folder's page
  showStatus: { type: Boolean, default: false },
})
const emit = defineEmits(['toggle'])
</script>

<template>
  <ul class="kb-tree">
    <li v-for="f in node.folders" :key="`f${f.id}`">
      <div :class="['kb-folder', { active: f.id === activeFolder }]">
        <button type="button" class="kb-toggle" :aria-expanded="open.has(f.id)" :aria-label="open.has(f.id) ? 'Close folder' : 'Open folder'" @click="emit('toggle', f.id)">{{ open.has(f.id) ? '▾' : '▸' }}</button>
        <RouterLink v-if="folderLinks" :to="`${base}?folder=${f.id}`" @click="open.has(f.id) || emit('toggle', f.id)">📁 {{ f.name }}</RouterLink>
        <button v-else type="button" class="link-button" @click="emit('toggle', f.id)">📁 {{ f.name }}</button>
      </div>
      <KbTree v-if="open.has(f.id)" :node="f" :base="base" :open="open" :active="active" :active-folder="activeFolder"
              :folder-links="folderLinks" :show-status="showStatus" @toggle="(id) => emit('toggle', id)" />
    </li>
    <li v-for="a in node.articles" :key="a.id">
      <RouterLink :to="`${base}/${a.id}`" :class="['kb-leaf', { active: a.id === active }]">
        {{ a.title }}
        <span v-if="showStatus && a.status === 'draft'" class="muted small">(draft)</span>
        <span v-if="showStatus && a.audience === 'internal'" class="muted small" title="Staff only">🔒</span>
      </RouterLink>
    </li>
  </ul>
</template>
