# TODO

Planned work, roughly in order of interest. Remove an item when its PR merges.

- [ ] **Auto-assign within assignment groups.** An option on an assignment group to assign new tickets for it to one of its members automatically (e.g. round-robin, or whoever has the fewest open tickets).

## Before 1.0

1.0.0 promises a stable API, configuration and data model: after it, breaking changes need 2.0.0. These settle what is still moving and make changes safe to ship.

- [ ] **Tests in the repository.** The tests and the workflow that runs them live in the repo: a GitHub Actions workflow in `.github/workflows/` runs `cargo test` and the frontend build (and frontend tests, once there are some) on every pull request, so a failing test can't be merged or released. Today `docker.yml` only builds the image.
- [ ] **Ticket history (audit log).** Record every change to a ticket (field, old and new value, who, when), including changes made by the system user and resolve rules, and show it on a separate **History** tab on the ticket page, leaving the main tab as it is.
- [ ] **Priority from users affected and degradation.** Every ticket has two fields, *users affected* (e.g. one person, a team, a site or department, everyone) and *degradation* (e.g. minor inconvenience, degraded or slow, partly unusable, completely down), and a priority P1–P4. A matrix in Settings maps each pair to a priority. A site-wide setting, chosen by an admin, decides how the priority is set:
  - **Automatic:** the priority always follows the matrix and can't be edited.
  - **Suggested:** the matrix sets the priority, and whoever works the ticket can still change the P-value directly.

  Show the priority in lists and queues, and allow `priority:` in search. Health-check tickets set both fields from the outage.
- [ ] **Security review.** Webhook tokens, uploads (images, logo), OIDC and sessions, cookie settings, and rate limiting failed sign-ins.
- [ ] **Restore drill.** Restore a backup from `data/backups/` into a scratch instance, check that it starts and the data is complete, and document the steps.
- [ ] **Stable API reference.** Review docs-hub `08-api.md` as the 1.0 contract: consistent names and errors, nothing internal exposed.
- [ ] **Release 1.0.0.** Once the items above are done: bump to `1.0.0`, tag and release, and pin docs-hub to it.

## After 1.0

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
