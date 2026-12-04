<script setup>
// A search input with a dropdown: autocomplete for inline filters
// (type "assigned:" and pick a person), then, if given, live results and a
// "search for more" row. Arrow keys move through the dropdown, Enter or Tab
// picks, Escape closes.
import { ref, computed, watch, nextTick } from 'vue'
import { suggest, applySuggestion, highlight, wordsIn, KIND_LABELS } from '../search'
import { statusLabel } from '../api'

const props = defineProps({
  modelValue: { type: String, default: '' },
  placeholder: { type: String, default: 'Search' },
  // Live results to list under the suggestions; null for none.
  results: { type: Array, default: null },
  total: { type: Number, default: 0 },
  loading: Boolean,
  // Show a "Search for more" row at the end.
  more: Boolean,
})
const emit = defineEmits(['update:modelValue', 'submit', 'choose'])

const input = ref(null)
const open = ref(false)
const active = ref(-1)
const suggestion = ref({ token: null, items: [] })
let seq = 0

async function refreshSuggestions() {
  const el = input.value
  const caret = el ? el.selectionStart : props.modelValue.length
  const mine = ++seq
  const s = await suggest(props.modelValue, caret)
  if (mine === seq) suggestion.value = s
}

const items = computed(() => {
  const list = suggestion.value.items.map((s) => ({ type: 'suggest', ...s }))
  if (props.results) list.push(...props.results.map((hit) => ({ type: 'hit', hit })))
  if (props.more && props.modelValue.trim()) list.push({ type: 'more' })
  return list
})
const words = computed(() => wordsIn(props.modelValue))

watch(items, () => {
  if (active.value >= items.value.length) active.value = items.value.length - 1
})

function onInput(e) {
  emit('update:modelValue', e.target.value)
  open.value = true
  active.value = -1
  nextTick(refreshSuggestions)
}

async function pick(item) {
  if (item.type === 'suggest') {
    const { text, caret } = applySuggestion(props.modelValue, suggestion.value.token, item.insert)
    emit('update:modelValue', text)
    await nextTick()
    input.value.focus()
    input.value.setSelectionRange(caret, caret)
    active.value = -1
    refreshSuggestions()
  } else if (item.type === 'hit') {
    open.value = false
    emit('choose', item.hit)
  } else {
    open.value = false
    emit('submit')
  }
}

function onKeydown(e) {
  const n = items.value.length
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    if (!n) return
    e.preventDefault()
    open.value = true
    // -1 is the input itself; moving past either end wraps around through it.
    const next = active.value + (e.key === 'ArrowDown' ? 1 : -1)
    active.value = next >= n ? -1 : next < -1 ? n - 1 : next
  } else if (e.key === 'Enter') {
    e.preventDefault()
    if (open.value && active.value >= 0) pick(items.value[active.value])
    else {
      open.value = false
      emit('submit')
    }
  } else if (e.key === 'Tab' && open.value && suggestion.value.items.length && !e.shiftKey) {
    e.preventDefault()
    const i = active.value >= 0 && items.value[active.value].type === 'suggest' ? active.value : 0
    pick(items.value[i])
  } else if (e.key === 'Escape') {
    if (open.value) {
      // Close the dropdown only; a search input would otherwise also clear.
      e.preventDefault()
      e.stopPropagation()
      open.value = false
    } else input.value.blur()
  }
}

function onFocus() {
  open.value = true
  refreshSuggestions()
}

// Closing on blur waits a moment so a click on the dropdown still lands.
function onBlur() {
  setTimeout(() => (open.value = false), 150)
}

defineExpose({
  focus: (caretAtEnd) => {
    input.value.focus()
    if (caretAtEnd) {
      const n = props.modelValue.length
      input.value.setSelectionRange(n, n)
    }
    refreshSuggestions()
  },
})
</script>

<template>
  <div class="searchbox" role="combobox" :aria-expanded="open && items.length > 0" aria-haspopup="listbox">
    <input ref="input" type="search" :value="modelValue" :placeholder="placeholder" autocomplete="off" spellcheck="false"
           aria-autocomplete="list" @input="onInput" @keydown="onKeydown" @focus="onFocus" @blur="onBlur"
           @click="refreshSuggestions" />
    <ul v-if="open && (items.length || loading)" class="search-drop" role="listbox">
      <li v-for="(item, i) in items" :key="i" role="option" :aria-selected="i === active"
          :class="['search-item', item.type, { active: i === active }]" @mousedown.prevent="pick(item)" @mousemove="active = i">
        <template v-if="item.type === 'suggest'">
          <span class="mono">{{ item.label }}</span>
          <span class="muted small">{{ item.hint }}</span>
        </template>
        <template v-else-if="item.type === 'hit'">
          <span class="kind">{{ KIND_LABELS[item.hit.kind] }}</span>
          <span class="hit-main">
            <span class="hit-title">
              <template v-for="(p, j) in highlight(item.hit.title, words)" :key="j"><mark v-if="p.hit">{{ p.text }}</mark><template v-else>{{ p.text }}</template></template>
            </span>
            <span v-if="item.hit.snippet || item.hit.subtitle" class="muted small hit-sub">
              <template v-for="(p, j) in highlight(item.hit.snippet || item.hit.subtitle, words)" :key="j"><mark v-if="p.hit">{{ p.text }}</mark><template v-else>{{ p.text }}</template></template>
            </span>
          </span>
          <span v-if="item.hit.status" :class="['badge', item.hit.status]">{{ statusLabel(item.hit.status) }}</span>
        </template>
        <template v-else>
          <span>Search for more<template v-if="total > (results?.length ?? 0)"> ({{ total }} results)</template> →</span>
          <span class="muted small">Enter</span>
        </template>
      </li>
      <li v-if="loading && !items.length" class="search-item muted small">Searching…</li>
      <li v-else-if="results && !results.length && !loading && modelValue.trim() && !suggestion.items.length" class="search-item muted small">No matches</li>
    </ul>
  </div>
</template>
