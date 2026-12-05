# TODO

Planned work, roughly in order of interest. Remove an item when its PR merges.

- [ ] **Notifications.** In-app notifications, e.g. when a ticket is assigned to you or updated.
- [ ] **Personalisation.** Per-instance branding, so each environment (e.g. production and non-production) can be told apart: its own title in the browser tab and in the top-left of the app.
- [ ] **System user for automatic tickets.** Tickets opened by webhooks (and other automation) are opened by a built-in *system* user instead of the admin who added the webhook. The system user is hidden everywhere, including from admins (user lists, pickers, search), and can never sign in.
- [ ] **Auto-assign within assignment groups.** An option on an assignment group to assign new tickets for it to one of its members automatically (e.g. round-robin, or whoever has the fewest open tickets).
