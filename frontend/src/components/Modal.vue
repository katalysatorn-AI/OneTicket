<script setup>
import { ref, watch, onMounted } from 'vue'

// A modal dialog built on <dialog>, so focus trapping and Esc come from the
// browser. It is teleported to <body> so its form never ends up nested in a
// form on the page. v-model:open shows and hides it.
const open = defineModel('open', { default: false })
defineProps({ title: String })

const el = ref(null)
function sync() {
  if (!el.value) return
  if (open.value && !el.value.open) el.value.showModal()
  if (!open.value && el.value.open) el.value.close()
}
watch(open, sync)
onMounted(sync)
</script>

<template>
  <Teleport to="body">
    <dialog ref="el" class="modal" @close="open = false" @click.self="open = false">
      <div class="modal-body stack">
        <div class="row between">
          <h2 class="modal-title">{{ title }}</h2>
          <button type="button" class="link" aria-label="Close" @click="open = false">✕</button>
        </div>
        <slot v-if="open" />
      </div>
    </dialog>
  </Teleport>
</template>
