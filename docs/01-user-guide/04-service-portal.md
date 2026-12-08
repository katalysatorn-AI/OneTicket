# Service portal

The service portal is a simpler app where people **raise requests** and **follow their own tickets**. It runs in the same container as OneTicket, on its **own port**: `8480` inside the container, published as `ONETICKET_PORTAL_PORT` (default `8480`). Give it its own site in the reverse proxy, e.g. `help.example.com`. `PORTAL_PORT=off` turns it off. See [Installation](01-installation.md#configuration-env).

## Signing in

Anyone with a OneTicket account signs in to the portal: a local password or any [OIDC provider](08-authentication.md). For SSO, set `PORTAL_PUBLIC_URL` and register the portal's callback at the provider too: `<PORTAL_PUBLIC_URL>/api/auth/oidc/<slug>/callback`.

The portal has its own session: signing in or out there doesn't touch the main app. It only serves its own API, sign-in and branding; the staff API isn't reachable on its port.

Every user is also a [contact](03-contacts.md). A ticket raised on the portal names the requester as its contact, and the requester is its creator.

## The catalogue

The portal's home page lists the **forms** open to you, grouped by category, with a search box. Below them, **General request** is always there for everyone: a short description, details, who is affected and how bad it is.

## Forms

Admins set forms up under **Settings → Service portal**:

- **Name, description, category, order** and whether it's **on the portal**.
- **Who can use it:** members of any ticked group. Tick none for everyone.
- **Variables:** what the requester fills in. Each has a **key** (letters, digits and `_`), a label, help text, *required*, and a kind:

  | Kind | The requester enters | Fills in |
  |---|---|---|
  | Text | a line (500 characters at most) | the text |
  | Long text | several lines | the text |
  | Choice | one of the options (one per line) | the option |
  | Date | a date | `YYYY-MM-DD` |
  | Person | someone with an account | their name |
  | Configuration Item | a CI that isn't retired | its name; the CI is also added to the ticket |

- **The ticket:** templates for the short description, the description (Markdown) and a **starting note**, added as an internal note for the team, e.g. a checklist. `{{key}}` is replaced by a variable's value and `{{requester}}` by the requester's name.
- **Assignment group** (or the default group), **users affected** and **degradation** (so the [priority matrix](02-tickets.md#priority) sets the priority and its [SLA](02-tickets.md#slas-and-due-dates)), and **Configuration Items** every ticket from the form gets.

Deleting a form keeps the tickets raised from it. The list shows how many there are.

## My tickets

**My tickets** lists the tickets you raised, or that name you as a contact: *Open*, *Resolved* or *All*. A ticket shows its status, when it was raised and expected (its due date), its description and its **public notes**. Internal notes stay hidden.

You can **reply** while the ticket isn't closed. A reply is a public note, shown to staff in the ticket's History and not emailed. It notifies the ticket's assignee as other notes do. Your own reply doesn't count as the first response for the SLA.

## Satisfaction surveys

When [satisfaction surveys](02-tickets.md#satisfaction-surveys) are on, a contact whose ticket is resolved gets an email with a link to `/s/…` on the portal. It opens a short form: 1 to 5 stars and an optional comment. No sign-in is needed, and the answer can be changed until the link expires (14 days).
