<script setup>
import { ref, computed, onMounted } from 'vue'
import { api } from '../../api'
import { IMPACTS, DEGRADATIONS } from '../../priority'
import CiPicker from '../../components/CiPicker.vue'

// Service portal forms ("canned tickets"): what users can raise on the
// portal, who may use each one, and how it fills in the ticket.
const KINDS = [
  ['text', 'Text'],
  ['textarea', 'Long text'],
  ['choice', 'Choice'],
  ['date', 'Date'],
  ['user', 'Person'],
  ['ci', 'Configuration Item'],
]
const forms = ref([])
const groups = ref([])
const info = ref(null)
const editing = ref(null)
const ciPick = ref(null)
const msg = ref('')
const error = ref('')

const portalUrl = computed(() => {
  const i = info.value
  if (!i || !i.port) return null
  return i.url || `${location.protocol}//${location.hostname}:${i.port}`
})
const assignmentGroups = computed(() => groups.value.filter((g) => g.is_assignment))

async function load() {
  forms.value = await api.portalForms()
}
onMounted(async () => {
  ;[groups.value, info.value] = await Promise.all([api.groups(), api.portalInfo().catch(() => null)])
  await load()
})

function blank() {
  return {
    name: '', description: '', category: '', title_template: '', description_template: '', note_template: '',
    assignment_group_id: null, impact: 'one', degradation: 'minor', enabled: true, position: 0,
    group_ids: [], ci_ids: [], cis: [], variables: [],
  }
}
function edit(f) {
  msg.value = error.value = ''
  editing.value = f
    ? { ...JSON.parse(JSON.stringify(f)), variables: f.variables.map((v) => ({ ...v, optionsText: v.options.join('\n') })) }
    : blank()
}
function addVariable() {
  editing.value.variables.push({ key: '', label: '', kind: 'text', required: false, options: [], optionsText: '', help: '' })
}
function move(i, d) {
  const vs = editing.value.variables
  const j = i + d
  if (j < 0 || j >= vs.length) return
  ;[vs[i], vs[j]] = [vs[j], vs[i]]
}
function addCi(c) {
  if (!c) return
  const e = editing.value
  if (!e.ci_ids.includes(c.id)) {
    e.ci_ids.push(c.id)
    e.cis.push([c.id, c.name])
  }
  ciPick.value = null
}
function removeCi(id) {
  const e = editing.value
  e.ci_ids = e.ci_ids.filter((c) => c !== id)
  e.cis = e.cis.filter((c) => c[0] !== id)
}
async function save() {
  msg.value = error.value = ''
  const e = editing.value
  const body = {
    ...e,
    assignment_group_id: e.assignment_group_id || null,
    position: Number(e.position) || 0,
    variables: e.variables.map(({ optionsText, ...v }) => ({
      ...v,
      key: v.key.trim(),
      options: v.kind === 'choice' ? optionsText.split('\n').map((o) => o.trim()).filter(Boolean) : [],
    })),
  }
  try {
    const saved = e.id ? await api.updatePortalForm(e.id, body) : await api.createPortalForm(body)
    await load()
    edit(saved)
    msg.value = 'Saved.'
  } catch (err) {
    error.value = err.message
  }
}
async function remove() {
  const e = editing.value
  if (!confirm(`Delete the form “${e.name}”? Tickets raised from it stay.`)) return
  await api.deletePortalForm(e.id)
  editing.value = null
  await load()
}
const placeholder = (k) => `{{${k || 'key'}}}`
const who = (f) => (f.groups.length ? f.groups.map((g) => g[1]).join(', ') : 'Everyone')
</script>

<template>
  <h2>Service portal</h2>
  <p class="muted small">
    The portal is a simpler page where people raise tickets from these forms and follow their own tickets.
    Everyone who can sign in can use it; the general request is always there.
    <template v-if="portalUrl"> It is at <a :href="portalUrl" target="_blank" rel="noopener">{{ portalUrl }}</a>.</template>
    <template v-else-if="info"> It is turned off (<code>PORTAL_PORT=off</code>).</template>
  </p>

  <div class="card stack">
    <div class="row between">
      <h3 class="card-title">Forms</h3>
      <button type="button" @click="edit(null)">New form</button>
    </div>
    <div class="table-wrap">
      <table>
        <thead><tr><th>Name</th><th>Category</th><th>Who can use it</th><th>Variables</th><th>Tickets</th><th></th></tr></thead>
        <tbody>
          <tr v-for="f in forms" :key="f.id" :class="{ muted: !f.enabled }">
            <td><button type="button" class="link" @click="edit(f)">{{ f.name }}</button><span v-if="!f.enabled" class="small"> (off)</span></td>
            <td>{{ f.category || '—' }}</td>
            <td>{{ who(f) }}</td>
            <td>{{ f.variables.length }}</td>
            <td>{{ f.ticket_count }}</td>
            <td><button type="button" class="link small" @click="edit(f)">Edit</button></td>
          </tr>
          <tr v-if="!forms.length"><td colspan="6" class="muted">No forms yet: people can only raise a general request.</td></tr>
        </tbody>
      </table>
    </div>
  </div>

  <form v-if="editing" class="card stack portal-form-editor" @submit.prevent="save">
    <h3 class="card-title">{{ editing.id ? `Edit “${editing.name}”` : 'New form' }}</h3>
    <div class="row">
      <label class="grow">Name <input v-model="editing.name" required maxlength="120" placeholder="e.g. New starter" /></label>
      <label class="grow">Category <input v-model="editing.category" maxlength="60" placeholder="e.g. Accounts" /></label>
      <label>Order <input v-model="editing.position" type="number" style="width:6em" /></label>
    </div>
    <label>Description <span class="hint">shown on the portal</span><input v-model="editing.description" maxlength="300" /></label>
    <label class="inline"><input v-model="editing.enabled" type="checkbox" /> On the portal</label>

    <fieldset class="stack">
      <legend>Who can use it</legend>
      <p class="muted small">Members of any ticked group. Tick none for everyone.</p>
      <div class="row wrap">
        <label v-for="g in groups" :key="g.id" class="inline"><input v-model="editing.group_ids" type="checkbox" :value="g.id" /> {{ g.name }}</label>
      </div>
    </fieldset>

    <fieldset class="stack">
      <legend>Variables</legend>
      <p class="muted small">
        Fields the requester fills in. Use <code v-pre>{{key}}</code> in the templates below; <code v-pre>{{requester}}</code> is the requester's name.
        A person or Configuration Item fills in its name; a Configuration Item is also added to the ticket.
      </p>
      <div v-for="(v, i) in editing.variables" :key="i" class="variable-row stack">
        <div class="row">
          <label>Key <input v-model="v.key" required pattern="[A-Za-z0-9_]+" maxlength="40" style="width:10em" placeholder="e.g. start_date" /></label>
          <label class="grow">Label <input v-model="v.label" required maxlength="120" placeholder="e.g. Start date" /></label>
          <label>Kind
            <select v-model="v.kind"><option v-for="k in KINDS" :key="k[0]" :value="k[0]">{{ k[1] }}</option></select>
          </label>
          <label class="inline"><input v-model="v.required" type="checkbox" /> Required</label>
        </div>
        <div class="row">
          <label class="grow">Help <input v-model="v.help" maxlength="200" placeholder="optional hint under the label" /></label>
          <label v-if="v.kind === 'choice'" class="grow">Options <span class="hint">one per line</span><textarea v-model="v.optionsText" rows="3" required /></label>
        </div>
        <div class="row">
          <button type="button" class="link small" :disabled="i === 0" @click="move(i, -1)">↑ Up</button>
          <button type="button" class="link small" :disabled="i === editing.variables.length - 1" @click="move(i, 1)">↓ Down</button>
          <button type="button" class="link small" @click="editing.variables.splice(i, 1)">Remove</button>
          <code class="muted small" v-text="placeholder(v.key)" />
        </div>
      </div>
      <div><button type="button" class="link" @click="addVariable">+ Add a variable</button></div>
    </fieldset>

    <fieldset class="stack">
      <legend>The ticket</legend>
      <label>Short description <input v-model="editing.title_template" required maxlength="200" placeholder="e.g. New starter: {{name}} on {{start_date}}" /></label>
      <label>Description <textarea v-model="editing.description_template" rows="5" placeholder="Markdown, with {{key}} placeholders" /></label>
      <label>Starting note <span class="hint">added as an internal note, e.g. a checklist for the team</span>
        <textarea v-model="editing.note_template" rows="4" /></label>
      <div class="row">
        <label class="grow">Assignment group
          <select v-model="editing.assignment_group_id">
            <option :value="null">The default group</option>
            <option v-for="g in assignmentGroups" :key="g.id" :value="g.id">{{ g.name }}</option>
          </select>
        </label>
        <label class="grow">Users affected
          <select v-model="editing.impact"><option v-for="x in IMPACTS" :key="x.value" :value="x.value">{{ x.label }}</option></select>
        </label>
        <label class="grow">Degradation
          <select v-model="editing.degradation"><option v-for="x in DEGRADATIONS" :key="x.value" :value="x.value">{{ x.label }}</option></select>
        </label>
      </div>
      <div class="stack">
        <span>Configuration Items <span class="hint">every ticket from this form gets these</span></span>
        <div v-if="editing.cis.length" class="row wrap">
          <span v-for="c in editing.cis" :key="c[0]" class="chip"><span class="mono">{{ c[0] }}</span> {{ c[1] }}
            <button type="button" class="link" :aria-label="`Remove ${c[1]}`" @click="removeCi(c[0])">×</button></span>
        </div>
        <CiPicker v-model="ciPick" hide-retired @update:model-value="addCi" />
      </div>
    </fieldset>

    <div class="row">
      <button>Save</button>
      <button type="button" class="link" @click="editing = null">Close</button>
      <button v-if="editing.id" type="button" class="link danger" @click="remove">Delete</button>
      <span v-if="msg" class="ok">{{ msg }}</span>
      <span v-if="error" class="error">{{ error }}</span>
    </div>
  </form>
</template>
