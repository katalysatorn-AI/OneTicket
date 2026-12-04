import { reactive } from 'vue'
import { api } from './api'

export const session = reactive({ user: null, loaded: false })

export async function loadSession() {
  try {
    session.user = await api.me()
  } catch {
    session.user = null
  }
  session.loaded = true
}
