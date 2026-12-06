# Authentication and SSO

Auth is pluggable (`backend/src/auth/`). Every sign-in method ends by calling `session::start(user_id)`, which sets an HttpOnly session cookie, so the rest of the app only ever sees a logged-in user.

- **Local** (`local.rs`): username + password, hashed with **argon2id** and a random per-user salt. Users created through SSO have no password unless an admin sets one.
- **OIDC** (`oidc.rs`): any OpenID Connect provider (PocketID, Authentik, Keycloak, Entra ID…), configured under **Settings → OIDC providers**. Each provider's settings, including the client secret, are stored sealed with `SECRET_KEY` (see [installation](01-installation.md#keys)); only its slug, name and whether it is enabled are stored readable.

## Sign-in limits and sessions

- **Failed password sign-ins** are limited: after 5 failures for one username, or 20 from one address, within 15 minutes, sign-in answers *too many failed sign-ins* (HTTP 429) until the 15 minutes are up. A successful sign-in clears the username's count. The limits are kept in memory and reset when OneTicket restarts. The address is the last `X-Forwarded-For` entry, which your reverse proxy adds; without a proxy it is the connection's address.
- **Sessions** last `SESSION_DAYS` and are an `HttpOnly`, `SameSite=Lax` cookie, `Secure` unless `COOKIE_SECURE=false`. The database keeps only a SHA-256 of each session token, so a copy of it can't be used to sign in. Upgrading to 0.17.0 signs everyone out once.
- **Set `PUBLIC_URL`** in production. Without it, the OIDC callback URL is worked out from the proxy's forwarded headers.
- Every response carries a Content-Security-Policy (the app's own scripts only, no framing), `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY` and `Referrer-Policy: same-origin`. HSTS is left to the reverse proxy.

## Setting up PocketID (or any OIDC provider)

1. Set `PUBLIC_URL` in `.env` to the address users reach OneTicket on, e.g. `https://tickets.example.com`, and restart.
2. In OneTicket, open **Settings → OIDC providers → Add provider**. Enter a name and the issuer URL (PocketID: its base URL, e.g. `https://id.example.com`), and save. Copy the **callback URL** it shows.
3. In PocketID, create an OIDC client with that callback URL. Copy its client ID and secret back into OneTicket and save. **Test connection** checks the issuer.
4. Optional: in **Settings → Groups**, open a group and add an OIDC mapping, e.g. PocketID group `oneticket-admins` → Administrators.

Defaults: scopes `openid email profile groups`, groups claim `groups`. For Keycloak-style roles use a dotted path such as `realm_access.roles`.

## How an OIDC sign-in works

1. The login button goes to `/api/auth/oidc/<slug>/login`. OneTicket reads the provider's `/.well-known/openid-configuration`, stores a single-use `state`, a `nonce` and a PKCE verifier, and redirects to the provider.
2. The provider sends the browser back to `/api/auth/oidc/<slug>/callback` with a code. OneTicket checks the `state` (single use, 10 minutes), then swaps the code for tokens server to server, using the client secret and PKCE verifier.
3. It verifies the ID token: signature against the provider's published keys (JWKS), issuer, audience (your client ID), expiry and nonce. Missing claims such as groups are filled from the userinfo endpoint.
4. It finds the OneTicket user, in this order:
   - a user already linked to this provider + subject (`sub`);
   - **adoption**: if allowed for the provider (on by default), the existing user whose email matches, *only if the provider says `email_verified` is true*, and only if that email was set by an administrator or a provider (see below). A user already linked to the same provider under a different `sub` is not adopted. The identity is then linked, so later sign-ins use `sub`, not email;
   - **auto-create**: if allowed, a new SSO-only user, named from `preferred_username` (or the email) with a number added if taken. The email is kept only if the provider verified it.
5. The provider's profile data is synced: the user's name (if the provider sends one) and email (if verified and not used by another user) are copied over on every sign-in, and those fields become **managed by the provider**.
6. Group mappings for that provider are applied: the user is added to mapped groups they have at the provider and removed from ones they've lost. Memberships added by hand are never removed, and a sync never removes the last administrator.
7. A normal session starts and the user lands where they were going.

## Email adoption trade-off

Anyone who controls an email address at the provider gets the OneTicket account with that email. That's why adoption requires `email_verified`, and why it can be turned off per provider. With adoption off, an SSO sign-in whose email already belongs to an account is refused rather than creating a duplicate. Keep it on only for providers you control, such as your own PocketID.

The email on the OneTicket side must be trustworthy too. Otherwise a user could set their email to a colleague's address and capture that colleague's first SSO sign-in, together with the groups (possibly admin) mapped from the colleague's provider groups. So:

- **Emails are unique** per user (case-insensitive).
- **Only administrators change user emails**, unless the *Let users change their own email* setting (Settings → Users) is on.
- An email a user sets themselves is marked **self-set** and is **never used for adoption**. The sign-in is refused with a message to ask an administrator. An admin can **Confirm email** on the user's page (or change the email) to make it trusted.

## Fields managed by the provider

Once a user signs in with SSO, the provider manages their **name** and **email** (each only if the provider supplies it; the email only if verified). Managed fields are refreshed on every sign-in and are read-only in OneTicket for everyone, administrators included; the profile pages show *Managed by &lt;provider&gt;*. If the provider sends a verified email that another user already has, the email isn't synced (and stays editable by admins) and a warning is logged. Unlinking the managing provider's identity makes the fields editable again.

> **For developers:** never loosen the `email_verified` requirement, and never adopt by an email the user set themselves (`users.email_self_set`).

## API tokens

Scripts and integrations use an **API token** instead of a session cookie: send `Authorization: Bearer ot_…` to any staff API endpoint. The request then acts as the token's user, with that user's rights. The service portal ignores tokens.

- **Personal tokens** act as the person who made them. Only admins and members of a group with *Members can create API tokens* can make them. Everyone can see and revoke the tokens they already have; removing the permission doesn't revoke them (admins do that from *All tokens*).
- **Service tokens** act as a **service account**: a user admins make that can't sign in. It has no password, SSO never adopts it by email, it isn't a contact and it doesn't count as an active admin left. Its groups decide what it may do; deactivating it stops all its tokens.
- Every token **expires**, after 1 to 730 days (the UI offers 30 days to 2 years). Owners revoke their own tokens; admins see and revoke every token.
- Tokens are stored as SHA-256 hashes with a short prefix (`ot_abc123…`) to recognise them. The token itself is shown once, when it's made. Last use is recorded at most once a minute.
- A token **can't make tokens** or service accounts (403); only a signed-in session can.

Manage them in *Settings → API tokens*: make a token (shown once, with a curl example) and list or revoke yours. Admins also see **Service accounts** and **All tokens** there.
