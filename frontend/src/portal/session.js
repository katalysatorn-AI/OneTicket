import { reactive } from 'vue'
import { portalApi } from './api'

// Who is signed in to the portal (its own session, separate from the staff app's).
export const me = reactive({ user: null, loaded: false })

export async function loadMe(force = false) {
  if (me.loaded && !force) return me.user
  me.user = await portalApi.me().catch(() => null)
  me.loaded = true
  return me.user
}
