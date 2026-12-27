# Changelog

All notable changes to OneTicket from 1.0.0 on, one section per release. Versions follow [Semantic Versioning](https://semver.org). Releases before 1.0.0 are listed on the [GitHub releases page](https://github.com/katalysatorn-AI/OneTicket/releases).

## 1.19.0 (2026-12-28)

### Added
- Recurring tickets: templates in Settings › Recurring tickets that open a ticket every so many days, weeks or months, for example for monthly patching, with its contacts, Configuration Items, priority and assignment group (#88).

## 1.18.1 (2026-12-09)

### Changed
- The project moved to the `katalysatorn-AI` GitHub organization. Links and git remotes now point to `github.com/katalysatorn-AI/OneTicket`; the old URLs redirect. Images are now published as `ghcr.io/katalysatorn-ai/oneticket`; switch your compose file to the new name. The old `ghcr.io/katalysatorn/oneticket` images stay available but get no new releases.

## 1.18.0 (2026-12-08)

### Added
- Satisfaction surveys: when turned on in Settings › Tickets, a resolved top-level ticket emails its contact a link to rate the help from 1 to 5 with a comment. Answers show on the ticket and in Reports (#87).

## 1.17.1 (2026-12-07)

### Changed
- Licensed under the shared Katalysatorn Noncommercial License (#81).

## 1.17.0 (2026-12-07)

### Added
- OneTicket backs up its database before it runs migrations (#85).

### Changed
- The bundled updater sidecar is removed from the compose file (#85).
- The documentation lives in the repository's `docs/` folder, split into a user guide and a developer guide (#82, #84).

## 1.16.0 (2026-12-06)

### Added
- Knowledge base: articles in folders, for staff and on the service portal (#80).

## 1.15.0 (2026-12-06)

### Added
- Outgoing webhooks to Slack, Discord, ntfy or any JSON endpoint (#79).

## 1.14.0 (2026-12-06)

### Added
- Email in: OneTicket reads an IMAP mailbox and turns messages into tickets and notes (#78).

## 1.13.0 (2026-12-06)

### Added
- Bulk edit can change the priority (#77).

### Changed
- Attached files are included in emails and shown on the portal, and note emails carry the contact's access link (#77).

## 1.12.0 (2026-12-06)

### Added
- Contacts open their ticket through a single-use link sent by email (#76).

## 1.11.0 (2026-12-06)

### Added
- Bulk edit: change many tickets at once (#75).

## 1.10.0 (2026-12-06)

### Added
- Reports (#74).

## 1.9.0 (2026-12-06)

### Added
- Canned responses: reusable replies for notes (#73).

## 1.8.0 (2026-12-06)

### Added
- Watchers and @mentions on tickets (#72).

## 1.7.0 (2026-12-06)

### Added
- File attachments on tickets (#71).

## 1.6.0 (2026-12-06)

### Added
- API tokens (#70).

## 1.5.0 (2026-12-06)

### Added
- Maintenance mode for Configuration Items (#69).

## 1.4.0 (2026-12-06)

### Added
- Service portal (#68).

## 1.3.0 (2026-12-06)

### Added
- SLAs and due dates (#67).

## 1.2.0 (2026-12-06)

### Added
- Create a Configuration Item straight from the health checks page (#66).

## 1.1.0 (2026-12-06)

### Changed
- Clearer separation between parts of the UI (#65).

## 1.0.0 (2026-12-06)

First stable release: the API, configuration and data format are now covered by Semantic Versioning (#64).
