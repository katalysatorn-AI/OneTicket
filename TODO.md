# TODO

Planned work, roughly in order of interest. Remove an item when its PR merges.


## After 1.0

- [ ] **Service portal.** A simpler page for signed-in users to raise tickets from a catalogue of *canned tickets* that admins set up, e.g. "New starter", "Password reset" or "VPN not working". Each canned ticket assigns to a specific assignment group or queue, can add CIs and starting notes, and has **variables**: fields the requester fills in (text, choice, date, user, CI) that are filled into its title, description and notes. Requesters see and follow their own tickets there. The portal is served on its own port: the app's port plus 1 (8471 for the default 8470).
- [ ] **SLAs and due dates.** Response and resolution targets per priority, a due date on each ticket, and warnings in queues and notifications before a target is breached.
- [ ] **CI maintenance mode.** While a CI is in *maintenance*, health checks linked to it log outages but don't open or reopen tickets.
- [ ] **API tokens.** Personal and service tokens for scripts and integrations, with an expiry and admin revocation, so nothing needs a session cookie.
- [ ] **File attachments.** Attach any file (logs, PDFs) to a ticket or note, with a size limit, not only pasted images.
- [ ] **Watchers and @mentions.** Follow any ticket to get its notifications, and mention someone in a note (`@blair`) to notify them.
- [ ] **Canned responses.** Saved note texts with placeholders (`{contact}`, `{ticket}`) that resolvers insert into notes.
- [ ] **Reports.** Open tickets by group and priority, mean time to resolve, outages per CI, and CSV export.
- [ ] **Bulk edit.** Select tickets in a queue or search and change their status, group or assignee at once.
- [ ] **Contact access.** Contacts (who don't sign in) can see their ticket and reply to it through a single-use emailed link.
