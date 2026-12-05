<script setup>
import { ref, onMounted } from 'vue'
import { api } from '../../api'
import { grid, fromGrid, PRIORITIES, priorityLabel } from '../../priority'

// When resolved tickets close by themselves. Nobody closes tickets by hand,
// and closed tickets are read-only.
// Also the default assignment group new tickets get when none is chosen.
const form = ref(null)
const groups = ref([])
const msg = ref('')
const error = ref('')

// Priority: the mode and the matrix (users affected × degradation).
const prio = ref(null)
const prioMsg = ref('')
const prioError = ref('')
const toPrio = (s) => ({ mode: s.mode, rows: grid(s.matrix) })

async function savePrio() {
  prioMsg.value = prioError.value = ''
  try {
    prio.value = toPrio(await api.savePriority({ mode: prio.value.mode, matrix: fromGrid(prio.value.rows) }))
    prioMsg.value = 'Saved.'
  } catch (e) {
    prioError.value = e.message
  }
}

onMounted(async () => {
  api.priority().then((s) => (prio.value = toPrio(s)))
  const [settings, all] = await Promise.all([api.ticketSettings(), api.groups()])
  groups.value = all.filter((g) => g.is_assignment)
  form.value = { ...settings, default_assignment_group_id: settings.default_assignment_group_id ?? '' }
})

async function save() {
  msg.value = error.value = ''
  try {
    const saved = await api.updateTicketSettings({
      close_after_days: Number(form.value.close_after_days),
      default_assignment_group_id: form.value.default_assignment_group_id || null,
    })
    form.value = { ...saved, default_assignment_group_id: saved.default_assignment_group_id ?? '' }
    msg.value = 'Saved.'
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <h2>Tickets</h2>
  <p class="muted small">
    Resolvers set a ticket to <strong>resolved</strong>, never to closed. A resolved ticket closes by itself after the
    number of days below, unless it's reopened first. A <strong>closed</strong> ticket is read-only: no edits, notes or
    new child or parent tickets. If the problem comes back, it gets a new ticket (health checks do this too).
  </p>
  <form v-if="form" class="card stack" @submit.prevent="save">
    <label>Close resolved tickets after
      <span class="row"><input v-model="form.close_after_days" type="number" min="1" max="365" required style="width:7em" /> days</span>
      <span class="hint">Between 1 and 365. A change applies to tickets that are already resolved, counted from when they were resolved.</span>
    </label>
    <label>Default assignment group
      <select v-model="form.default_assignment_group_id">
        <option value="">None</option>
        <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
      </select>
      <span class="hint">
        New tickets get this group when nobody picks one, including tickets opened by health checks and webhooks.
        The new-ticket form starts with it selected; choosing <em>None</em> there still creates a ticket without a group.
        Only assignment groups can be chosen (mark one in <RouterLink to="/settings/groups">Groups</RouterLink>).
      </span>
    </label>
    <div class="row">
      <button>Save</button>
      <span v-if="msg" class="ok">{{ msg }}</span>
      <span v-if="error" class="error">{{ error }}</span>
    </div>
  </form>

  <h2>Priority</h2>
  <p class="muted small">
    Every ticket has <strong>users affected</strong> and <strong>degradation</strong>. The matrix turns each pair into a
    priority, P1 (highest) to P4. Health-check tickets are set to everyone, completely down.
  </p>
  <form v-if="prio" class="card stack" @submit.prevent="savePrio">
    <fieldset class="stack">
      <legend>How the priority is set</legend>
      <label class="inline"><input v-model="prio.mode" type="radio" value="suggested" />
        <span><strong>Suggested</strong>: the matrix sets it, and whoever works the ticket can still change it.</span></label>
      <label class="inline"><input v-model="prio.mode" type="radio" value="automatic" />
        <span><strong>Automatic</strong>: it always follows the matrix and can't be changed by hand. Saving brings every
          ticket that isn't closed in line with the matrix.</span></label>
    </fieldset>
    <table class="priority-matrix">
      <thead>
        <tr><th>Users affected ↓ · Degradation →</th><th v-for="c in prio.rows[0].cells" :key="c.degradation.value">{{ c.degradation.label }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="r in prio.rows" :key="r.impact.value">
          <th>{{ r.impact.label }}</th>
          <td v-for="c in r.cells" :key="c.degradation.value">
            <select v-model.number="c.priority" :class="['prio', `p${c.priority}`]" :aria-label="`${r.impact.label}, ${c.degradation.label}`">
              <option v-for="p in PRIORITIES" :key="p" :value="p">{{ priorityLabel(p) }}</option>
            </select>
          </td>
        </tr>
      </tbody>
    </table>
    <div class="row">
      <button>Save</button>
      <span v-if="prioMsg" class="ok">{{ prioMsg }}</span>
      <span v-if="prioError" class="error">{{ prioError }}</span>
    </div>
  </form>
</template>
