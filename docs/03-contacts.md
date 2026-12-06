# Contacts

Contacts are the people a ticket is about: the **affected user / caller**.

A contact is a name and an optional email address (unique when set). Contacts themselves can't sign in and have no groups.

**Every user is also a contact** (since 1.4.0). A user's contact follows their name and email; it takes the user's email only if no other contact has it. When a user is added whose email a contact already has, that contact becomes theirs. A user's contact is marked **user** on the Contacts page and can't be edited or deleted on its own: change the user instead. Contacts without a user are callers who never sign in. On the [service portal](11-service-portal.md), a ticket's contact is the person who raised it. A ticket can have **any number of contacts**, and [public notes](02-tickets.md#notes) are emailed to all of them in one email.

- Anyone signed in can add and edit contacts on the **Contacts** page.
- On a ticket, the *Contacts* field shows each contact with a × to remove it. Search below it to add another. If nobody matches, choose *Create new contact* to add one in a pop-up; a smaller *Not listed?* link does the same when there are matches. Changes save straight away.
- New child and parent tickets start with the ticket's contacts.
- The *Contacts* page shows how many tickets name each contact.
- Only admins can delete a contact. Deleting it removes it from any tickets that named it.

## Access links

Contacts never sign in, but staff can email one a **single-use link** to their ticket: *Send an access link* under the ticket's *Contacts* (contacts with an email address only). It needs SMTP and `PORTAL_PUBLIC_URL`; without them the button says so.

- Public notes also carry a fresh link for each contact, once `PORTAL_PUBLIC_URL` is set (see [Notes](02-tickets.md#notes)).
- The email carries `<PORTAL_PUBLIC_URL>/c/<token>`, valid for **7 days**. An internal note records who it went to. If the email can't be sent, the link is deleted.
- Opening it on the service portal redeems the token **once** for a **one-day** session; using it again fails ("already used or expired: ask for a new one").
- The contact sees the title, status, **public notes only** and their files, and can reply. A reply is a public note labelled "Name (contact)": not emailed, it notifies followers as usual, and it doesn't count as the team responding for the SLA. *Leave this page* ends the session.
- Only SHA-256 hashes of tokens are stored. The session cookie `oneticket_contact` is HttpOnly, SameSite=Strict, limited to `/api/portal/contact`, and reaches only its own ticket while the contact is still on it.
