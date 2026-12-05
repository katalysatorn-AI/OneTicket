# TODO

Planned work, roughly in order of interest. Remove an item when its PR merges.


## Before 1.0

1.0.0 promises a stable API, configuration and data model: after it, breaking changes need 2.0.0. These settle what is still moving and make changes safe to ship.

- [ ] **Priority from users affected and degradation.** Every ticket has two fields, *users affected* (e.g. one person, a team, a site or department, everyone) and *degradation* (e.g. minor inconvenience, degraded or slow, partly unusable, completely down), and a priority P1–P4. A matrix in Settings maps each pair to a priority. A site-wide setting, chosen by an admin, decides how the priority is set:
  - **Automatic:** the priority always follows the matrix and can't be edited.
  - **Suggested:** the matrix sets the priority, and whoever works the ticket can still change the P-value directly.

  Show the priority in lists and queues, and allow `priority:` in search. Health-check tickets set both fields from the outage.
- [ ] **Security review.** Webhook tokens, uploads (images, logo), OIDC and sessions, cookie settings, and rate limiting failed sign-ins.
- [ ] **Full encryption (option).** A setting to encrypt all data at rest, not only stored secrets: the whole database (e.g. SQLCipher), uploaded images and the backups in `data/backups/`, with the key from `SECRET_KEY` / `secret.key`. Off by default; turning it on encrypts an existing database in place. Document key loss (data is unrecoverable) and key rotation.
- [ ] **Restore drill.** Restore a backup from `data/backups/` into a scratch instance, check that it starts and the data is complete, and document the steps.
- [ ] **Stable API reference.** Review docs-hub `08-api.md` as the 1.0 contract: consistent names and errors, nothing internal exposed.
- [ ] **Release 1.0.0.** Once the items above are done: bump to `1.0.0`, tag and release, and pin docs-hub to it.

## After 1.0

- [ ] **Clearer separation in the UI.** Pages are sometimes hard to follow because sections run into each other. Make the boundaries more obvious: between cards on the ticket page (details, History, related tickets), between entries in History (notes vs. changes, who and when), and between fields and groups in forms and settings. Stronger headings, spacing, borders or background tints, consistently in light and dark themes.
- [ ] **Service portal.** A simpler page for signed-in users to raise tickets from a catalogue of *canned tickets* that admins set up, e.g. "New starter", "Password reset" or "VPN not working". Each canned ticket assigns to a specific assignment group or queue, can add CIs and starting notes, and has **variables**: fields the requester fills in (text, choice, date, user, CI) that are filled into its title, description and notes. Requesters see and follow their own tickets there.
- [ ] **SLAs and due dates.** Response and resolution targets per priority, a due date on each ticket, and warnings in queues and notifications before a target is breached.
- [ ] **CI maintenance mode.** While a CI is in *maintenance*, health checks linked to it log outages but don't open or reopen tickets.
- [ ] **API tokens.** Personal and service tokens for scripts and integrations, with an expiry and admin revocation, so nothing needs a session cookie.
- [ ] **File attachments.** Attach any file (logs, PDFs) to a ticket or note, with a size limit, not only pasted images.
- [ ] **Watchers and @mentions.** Follow any ticket to get its notifications, and mention someone in a note (`@blair`) to notify them.
- [ ] **Canned responses.** Saved note texts with placeholders (`{contact}`, `{ticket}`) that resolvers insert into notes.
- [ ] **Reports.** Open tickets by group and priority, mean time to resolve, outages per CI, and CSV export.
- [ ] **Bulk edit.** Select tickets in a queue or search and change their status, group or assignee at once.
- [ ] **Contact access.** Contacts (who don't sign in) can see their ticket and reply to it through a single-use emailed link.
