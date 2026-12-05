<script setup>
import { computed, ref, watch } from 'vue'
import { branding, initialFor } from '../branding'

// The instance's logo, shown before its title: the uploaded image, or a
// rounded square with the first letter of the site's domain. `src` shows a
// preview instead (Settings).
const props = defineProps({ src: { type: String, default: undefined }, large: Boolean })

const url = computed(() => (props.src !== undefined ? props.src : branding.logo))
const broken = ref(false)
watch(url, () => (broken.value = false))
const letter = computed(() => initialFor(window.location.hostname, branding.title))
</script>

<template>
  <img v-if="url && !broken" :src="url" alt="" class="brand-mark" :class="{ large }" @error="broken = true" />
  <span v-else class="brand-mark initial" :class="{ large }" aria-hidden="true">{{ letter }}</span>
</template>
