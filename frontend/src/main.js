import { createApp } from 'vue'
import { createRouter, createWebHistory } from 'vue-router'
import App from './App.vue'
import Login from './views/Login.vue'
import TicketList from './views/TicketList.vue'
import TicketDetail from './views/TicketDetail.vue'
import { session, loadSession } from './session'
import './style.css'

const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: '/', redirect: '/tickets' },
    { path: '/login', component: Login, meta: { public: true } },
    { path: '/tickets', component: TicketList },
    { path: '/tickets/:id', component: TicketDetail, props: true },
  ],
})

router.beforeEach(async (to) => {
  if (!session.loaded) await loadSession()
  if (!to.meta.public && !session.user) return { path: '/login', query: { next: to.fullPath } }
})

createApp(App).use(router).mount('#app')
