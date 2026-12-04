import { reactive } from 'vue'
import { api } from './api'
import { loadPrefs, clearPrefs } from './prefs'

export const session = reactive({ user: null, loaded: false })

// Call whenever a user signs in, so their preferences load before the next page.
export async function setUser(user) {
  session.user = user
  if (user) await loadPrefs()
  else clearPrefs()
}

export async function loadSession() {
  let user = null
  try {
    user = await api.me()
  } catch {
    // not signed in
  }
  await setUser(user)
  session.loaded = true
}
