# Contacts

Contacts are the people a ticket is about: the **affected user / caller**.

A contact is a name and an optional email address (unique when set). Contacts themselves can't sign in and have no groups.

**Every user is also a contact** (since 1.4.0). A user's contact follows their name and email; it takes the user's email only if no other contact has it. When a user is added whose email a contact already has, that contact becomes theirs. A user's contact is marked **user** on the Contacts page and can't be edited or deleted on its own: change the user instead. Contacts without a user are callers who never sign in. On the [service portal](11-service-portal.md), a ticket's contact is the person who raised it. A ticket can have **any number of contacts**, and [public notes](02-tickets.md#notes) are emailed to all of them in one email.

- Anyone signed in can add and edit contacts on the **Contacts** page.
- On a ticket, the *Contacts* field shows each contact with a × to remove it. Search below it to add another. If nobody matches, choose *Create new contact* to add one in a pop-up; a smaller *Not listed?* link does the same when there are matches. Changes save straight away.
- New child and parent tickets start with the ticket's contacts.
- The *Contacts* page shows how many tickets name each contact.
- Only admins can delete a contact. Deleting it removes it from any tickets that named it.
