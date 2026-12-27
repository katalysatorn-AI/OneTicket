import { createApp } from 'vue'
import { createRouter, createWebHistory } from 'vue-router'
import App from './App.vue'
import Login from './views/Login.vue'
import TicketList from './views/TicketList.vue'
import TicketDetail from './views/TicketDetail.vue'
import Contacts from './views/Contacts.vue'
import Cis from './views/Cis.vue'
import Reports from './views/Reports.vue'
import KnowledgeBase from './views/kb/KnowledgeBase.vue'
import KbArticle from './views/kb/KbArticle.vue'
import KbFolder from './views/kb/KbFolder.vue'
import CiDetail from './views/CiDetail.vue'
import Search from './views/Search.vue'
import Settings from './views/settings/Settings.vue'
import Profile from './views/settings/Profile.vue'
import Preferences from './views/settings/Preferences.vue'
import Users from './views/settings/Users.vue'
import UserEdit from './views/settings/UserEdit.vue'
import Groups from './views/settings/Groups.vue'
import GroupEdit from './views/settings/GroupEdit.vue'
import OidcProviders from './views/settings/OidcProviders.vue'
import OidcEdit from './views/settings/OidcEdit.vue'
import Smtp from './views/settings/Smtp.vue'
import MailIn from './views/settings/MailIn.vue'
import OutgoingWebhooks from './views/settings/OutgoingWebhooks.vue'
import NoteEmail from './views/settings/NoteEmail.vue'
import TicketSettings from './views/settings/Tickets.vue'
import Monitors from './views/settings/Monitors.vue'
import CiKinds from './views/settings/CiKinds.vue'
import Personalisation from './views/settings/Personalisation.vue'
import PortalForms from './views/settings/PortalForms.vue'
import ApiTokens from './views/settings/ApiTokens.vue'
import CannedResponses from './views/settings/CannedResponses.vue'
import RecurringTickets from './views/settings/RecurringTickets.vue'
import { session, loadSession } from './session'
import { getPref } from './prefs'
import { homeRoute } from './home'
import { api } from './api'
import { startTheme } from './theme'
import { startBranding } from './branding'
import './style.css'

const router = createRouter({
  history: createWebHistory(),
  routes: [
    // Home: the user's home queue (Settings → Preferences), else all tickets.
    {
      path: '/',
      component: { render: () => null },
      beforeEnter: async () => {
        const id = getPref('home.queue')
        return homeRoute(id, id ? await api.queues().catch(() => []) : [])
      },
    },
    { path: '/login', component: Login, meta: { public: true } },
    { path: '/tickets', component: TicketList },
    { path: '/tickets/:id', component: TicketDetail, props: true },
    { path: '/contacts', component: Contacts },
    { path: '/cis', component: Cis },
    { path: '/reports', component: Reports },
    {
      path: '/kb',
      component: KnowledgeBase,
      children: [
        { path: '', component: KbFolder },
        { path: ':id', component: KbArticle, props: true },
      ],
    },
    { path: '/cis/:id', component: CiDetail, props: true },
    { path: '/search', component: Search },
    {
      path: '/settings',
      component: Settings,
      children: [
        { path: '', redirect: '/settings/profile' },
        { path: 'profile', component: Profile },
        { path: 'preferences', component: Preferences },
        { path: 'tokens', component: ApiTokens },
        { path: 'canned-responses', component: CannedResponses },
        { path: 'recurring-tickets', component: RecurringTickets, meta: { admin: true } },
        { path: 'users', component: Users, meta: { admin: true } },
        { path: 'users/:id', component: UserEdit, props: true, meta: { admin: true } },
        { path: 'groups', component: Groups, meta: { admin: true } },
        { path: 'groups/:id', component: GroupEdit, props: true, meta: { admin: true } },
        { path: 'oidc', component: OidcProviders, meta: { admin: true } },
        { path: 'oidc/:id', component: OidcEdit, props: true, meta: { admin: true } },
        { path: 'email', component: Smtp, meta: { admin: true } },
        { path: 'email-in', component: MailIn, meta: { admin: true } },
        { path: 'outgoing-webhooks', component: OutgoingWebhooks, meta: { admin: true } },
        { path: 'note-email', component: NoteEmail, meta: { admin: true } },
        { path: 'tickets', component: TicketSettings, meta: { admin: true } },
        { path: 'ci-kinds', component: CiKinds, meta: { admin: true } },
        { path: 'portal', component: PortalForms, meta: { admin: true } },
        { path: 'personalisation', component: Personalisation, meta: { admin: true } },
        { path: 'health-checks', component: Monitors, meta: { admin: true } },
      ],
    },
  ],
})

router.beforeEach(async (to) => {
  if (!session.loaded) await loadSession()
  if (!to.meta.public && !session.user) return { path: '/login', query: { next: to.fullPath } }
  if (to.meta.admin && !session.user?.is_admin) return '/settings/profile'
})

startTheme()
startBranding()
createApp(App).use(router).mount('#app')
