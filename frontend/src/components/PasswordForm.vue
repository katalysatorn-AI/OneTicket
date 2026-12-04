<script setup>
import { ref } from 'vue'
import { api } from '../api'

// requireCurrent: true when users change their own password.
const props = defineProps({ userId: Number, requireCurrent: Boolean })
const emit = defineEmits(['saved'])
const current = ref('')
const next = ref('')
const confirm = ref('')
const msg = ref('')
const error = ref('')

async function submit() {
  msg.value = error.value = ''
  if (next.value !== confirm.value) return (error.value = 'Passwords do not match')
  try {
    await api.setPassword(props.userId, {
      current_password: props.requireCurrent ? current.value : undefined,
      new_password: next.value,
    })
    current.value = next.value = confirm.value = ''
    msg.value = 'Password updated.'
    emit('saved')
  } catch (e) {
    error.value = e.message
  }
}
</script>

<template>
  <form class="stack" @submit.prevent="submit">
    <label v-if="requireCurrent">Current password
      <input v-model="current" type="password" autocomplete="current-password" required />
    </label>
    <div class="grid2">
      <label>New password <input v-model="next" type="password" autocomplete="new-password" minlength="8" required /></label>
      <label>Confirm new password <input v-model="confirm" type="password" autocomplete="new-password" required /></label>
    </div>
    <div class="row">
      <button>{{ requireCurrent ? 'Change password' : 'Set password' }}</button>
      <span v-if="msg" class="ok">{{ msg }}</span>
      <span v-if="error" class="error">{{ error }}</span>
    </div>
  </form>
</template>
