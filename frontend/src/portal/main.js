// The service portal (portal.html): a separate, simpler app on its own port.
import { createApp } from 'vue'
import { createRouter, createWebHistory } from 'vue-router'
import '../style.css'
import { startBranding } from '../branding'
import PortalApp from './PortalApp.vue'
import { me, loadMe } from './session'

const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: '/login', component: () => import('./PortalLogin.vue'), meta: { public: true } },
    // A contact's emailed link (contact_access.rs): no sign-in.
    { path: '/s/:token', component: () => import('./Survey.vue'), props: true, meta: { public: true, contact: true } },
    { path: '/c/:token?', component: () => import('./ContactTicket.vue'), props: true, meta: { public: true, contact: true } },
    { path: '/', component: () => import('./Catalogue.vue') },
    { path: '/request/:id', component: () => import('./RequestForm.vue'), props: true },
    { path: '/tickets', component: () => import('./MyTickets.vue') },
    { path: '/tickets/:id', component: () => import('./PortalTicket.vue'), props: true },
    { path: '/kb/:id?', component: () => import('./KbHelp.vue'), props: true },
    { path: '/:rest(.*)*', redirect: '/' },
  ],
})

router.beforeEach(async (to) => {
  if (to.meta.contact) return
  await loadMe()
  if (!to.meta.public && !me.user) return { path: '/login', query: { next: to.fullPath } }
})

startBranding()
createApp(PortalApp).use(router).mount('#app')
