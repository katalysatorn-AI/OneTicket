# CIs (configuration items)

The app calls them **Configuration Items** throughout; these docs say CI for short. IDs stay `CI00001`.

A **CI** is a thing tickets are about: a service, an application, a server, a network device, a laptop. [Contacts](03-contacts.md) say *who* is affected; CIs say *what*. CIs are optional: without any, tickets work as before.

There is **one CI type**, as there is one ticket type. What a CI is comes from its **kind**, picked from a list admins keep in *Settings › Configuration Items* (it starts with Service, Application, Server, Network device and Laptop).

## Fields

- **ID:** `CI` plus a number, padded like ticket IDs: `CI00001`.
- **Name**, **kind**, and **status**: *active*, *maintenance* or *retired*. In *maintenance*, its [health checks log outages on it instead of opening tickets](10-health-checks.md#cis-in-maintenance).
- **Owner group:** its members can edit the CI.
- **Contact:** an optional [contact](03-contacts.md), e.g. whoever the CI belongs to.
- **Description** (markdown) and free **details**: name/value pairs such as IP address, serial number or location.

The **Configuration Items** page in the top bar lists them, with search by name or ID and filters for kind, status, owner group and top-level only.

## Parents and children

CIs cascade like tickets: a CI has at most one parent and any number of children, to any depth (a service, its servers, their disks). A CI page shows its breadcrumb and children, and *Add child CI* creates one under it. A CI can't be its own ancestor. Deleting a CI moves its children up to its parent.

## Who can do what

| | Who |
|---|---|
| See CIs | everyone signed in |
| Create a CI | admins, or members of the owner group it is created with |
| Edit a CI | admins, or members of its owner group. Handing a CI to a group you aren't in is refused |
| Add a note | everyone signed in |
| Delete a CI, manage kinds, reactivate | admins |

## Tickets

A ticket can be about any number of CIs. Pick them when creating a ticket (or a child or parent ticket), and change them on the ticket page. A CI page lists the tickets about it. Search with `ci:CI00003`, `ci:Plex` or `cikind:server` ([search](07-search.md#filters)); queues can use these filters too.

## Retiring a CI

Retire a CI once the work on it is done: decommissioning tickets come **before** retiring.

- A CI can't be retired while **open tickets** are about it. The error names them; resolve them first.
- A **retired CI is read-only** for everyone: no edits, no notes, no new child CIs.
- It **can't be added to tickets** (the pickers don't offer it). Tickets it was already on keep it.
- A new CI can't start out retired.
- An admin can **Reactivate** a CI retired by mistake; it goes back to *active*.

## History and notes

The **History** card on a CI shows its notes and every change to it, **newest first**, with the box for adding a note at the top. Notes are internal and never emailed. *Show changes* (on by default, shared with tickets, remembered per browser) can hide everything but the notes.

Each change shows who made it, when, and the old and new value. Recorded:

- creating the CI, its name, description, status, kind, owner group, contact and parent,
- attributes added, removed, changed or moved in the list,
- child CIs added or removed (on the parent, also when a child is deleted),
- tickets linked or unlinked,
- URL checks and webhook services linked or unlinked.

Who works as for [ticket history](02-tickets.md#history-and-notes): the user, how OneTicket made a change itself (e.g. *Webhook "Pangolin"*), or *OneTicket*.

History is recorded from 0.15.0 on. For older CIs it starts with when they were created, their notes, children and status changes. Before 0.15.0 status changes were logged as notes (*Status changed from active to retired.*); they now appear as changes instead.

## Health checks

URL checks and webhook services can be linked to a CI, so the tickets they open come with it. Pangolin services link by name automatically. See [linking checks to CIs](10-health-checks.md#linking-checks-to-cis). A CI page lists the checks that watch it. Webhook services without a CI get a *Create a CI* task ticket that creates or links one in a step ([CI tasks](10-health-checks.md#ci-tasks)).
