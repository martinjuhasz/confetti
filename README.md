# conf:etti

[![CI](https://github.com/martinjuhasz/confetti/actions/workflows/ci.yml/badge.svg)](https://github.com/martinjuhasz/confetti/actions/workflows/ci.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)](LICENSE)
![Requires iOS 27 or later](https://img.shields.io/badge/iOS%20%2F%20iPadOS-27%20or%20later-black.svg)

Set up your iPhone and iPad for the services you host yourself, without typing server names and passwords into
Settings on every device. **For iOS 27 and iPadOS 27 or later.**

If you run your own mail server, Nextcloud or Radicale for calendars and contacts, a WireGuard endpoint, a
private CA, and you do not use iCloud, every new phone in the household means the same half hour of tapping
through account forms. And when a password or a hostname changes, you do it again on each device.

conf:etti is a small web portal for exactly that. You describe the accounts and settings once, in forms. conf:etti turns
them into a configuration profile (`.mobileconfig`), the format iOS itself uses for this, and gives you a link
with a QR code. Scan it, install the profile, done: mail, calendars, contacts, Wi-Fi, VPN and certificates are
set up in one go. Change something later, publish, install again through the same link, and the new version
replaces the old one.

It is one container: a Rust service with an embedded Svelte interface, SQLite for storage, and the OpenID
Connect provider you already run (Pocket ID, Authentik, Keycloak, …) for sign-in.

![The overview: one card per profile, coloured by what it mainly contains](docs/screenshots/overview.jpg)

conf:etti is free software under the [AGPL-3.0](LICENSE). It is a young project, built for iOS and iPadOS from
version 27 on; the [changelog](CHANGELOG.md) says what changed and the [roadmap](ROADMAP.md) what is still missing.

## What it is for

- **A new phone.** One profile per person with mail, CalDAV, CardDAV and the home Wi-Fi instead of four account
  forms.
- **The whole family from one profile.** Write `{{username}}` and `{{password}}` into the fields and give each
  person their own values. conf:etti calls these variants.
- **Things iOS has no form for.** A root certificate of your own CA, a WireGuard tunnel, encrypted DNS pointing
  at your resolver, a home-screen icon for a self-hosted web app.
- **Changes.** A new mail server or a rotated password is one edit and one tap per device, and the old account
  does not linger next to the new one.
- **Profiles you already have.** Import an existing `.mobileconfig`, from Apple Configurator or from a provider,
  and keep maintaining it in conf:etti.

### What it is not

conf:etti is not an MDM. It does not enrol devices, cannot push anything to them, and cannot lock or erase them. You
install a profile yourself, on a device you hold in your hand, and you can remove it in Settings at any time.
That is the point: no Apple Business account, no push certificate, no supervision.

## Requirements

- **Devices: iOS 27 or iPadOS 27, or later.** Older versions are not supported. conf:etti writes encrypted DNS and the
  passcode policy as declarations, the successor of the payloads that Apple has deprecated, and leaves out
  settings that Apple is phasing out. There is no fallback for older devices.
- **Server:** Docker on amd64 or arm64, and an OpenID Connect provider.

## Features

- **26 payload kinds** for ordinary, unsupervised devices with iOS 27 or later:
  - Accounts: mail (IMAP/POP with SMTP), CalDAV, CardDAV, calendar subscription, Exchange, LDAP, Google
  - Network: Wi-Fi (shared password or 802.1X), VPN (WireGuard, IKEv2 also for single domains, IPsec, L2TP), encrypted DNS, cellular APN
  - Certificates: certificate, identity (PKCS #12), SCEP, ACME; Wi-Fi, VPN and mail payloads can refer to them
  - Device: web clip, passcode policy, restrictions, font, AirPrint printer, AirPlay password
- **Short forms.** A form shows what most people need; the rest is folded away under “Advanced”, which tells how
  many of its fields are in use.
- **VPN when it is needed:** connect automatically, only on cellular or only on Wi-Fi, never in your home network, or
  only for certain domains.
- **Encrypted DNS with exceptions:** use the DNS server of the network at home, and fall back to it if yours cannot
  be reached.
- **Custom payload (XML)** for everything without a form: paste the `<dict>` of any payload.
- **Import** of existing `.mobileconfig` files, signed ones included. A payload becomes a form only if the form
  reproduces every key of the original with the same value; otherwise it is kept verbatim.
- **Drafts and versions.** You edit a draft; publishing creates the next immutable version. Identifiers stay the
  same across versions, so a new version replaces the old one on the device.
- **Version comparison** between two versions, or between the draft and the latest version. Passwords never
  appear, only the fact that they changed.
- **Variants** for one profile in several forms: a set of placeholder values per person, device or mailbox.
- **Delivery by link** with QR code, expiry (1 hour to 30 days), optional single use and revocation. The link
  opens an install page that walks through the steps on the device.
- **Secrets at rest.** Passwords, private keys and the finished file of every version are encrypted with
  XChaCha20-Poly1305. The API never returns them; they exist in clear text only inside the downloaded profile.
- **API with tokens**, so that a script or an agent can set up and maintain profiles. The instance serves
  its own guide and an OpenAPI description; see [Automation](#automation).
- **Audit trail in the log:** one line per change, publication, link and download, without passwords and
  without link tokens.
- **English and German** interface, light and dark.

## Screenshots

A payload is a form. What differs per person goes into a field as a placeholder, and each variant brings its
own value for it:

![A CalDAV payload with a placeholder as user name, next to the placeholders of the profile](docs/screenshots/payloads.jpg)

## How it works

```
You (browser) ──OIDC──▶ conf:etti ──▶ SQLite (profiles, versions, encrypted secrets)
                          │
iPhone / iPad ──link──▶ install page ──▶ .mobileconfig
```

1. Sign in through your OpenID Connect provider. If you name a group, only its members get in.
2. Create a profile, add payloads, publish a version.
3. Create a link, scan the QR code with the device, open it in Safari and install the profile in Settings.
4. Later: change the draft, publish again, install again through the same link.

### Good to know

- conf:etti sees that a version was downloaded, not whether it was installed or removed again.
- Whoever has a link gets the passwords in clear text. That is why links expire and can be revoked. conf:etti does
  not need to be reachable from the internet; a device on your LAN or VPN is enough.
- With “Stolen Device Protection” turned on, iOS may make you wait an hour before it installs a profile. Give the
  link enough time.
- Before you install a new version of a profile with mail, calendar or contacts accounts, remove the old one from the
  device. When installed over it, iOS 27.2.1 dropped the passwords of calendars and contacts and asked for them.
  The install page and the profile itself say so.
- Profiles are delivered unsigned; iOS shows them as “Not Signed” and installs them all the same. Signing is on
  the [roadmap](ROADMAP.md).
- A password in a profile is stored on the device like one you typed in. An app-specific password per device or
  person is a good habit where your services offer one.

## Quick start

You need Docker and an OpenID Connect provider with a client for conf:etti and, unless everybody at that provider
may sign in, a group whose members may. Register `<CONFETTI_PUBLIC_URL>/auth/callback` as redirect URI.

Put the following into a `compose.yaml` and start it with `docker compose up -d`. The secrets come from the
environment or from a `.env` file next to it.

```yaml
services:
  confetti:
    image: ghcr.io/martinjuhasz/confetti:latest            # or a fixed version, such as 0.12.0
    restart: unless-stopped
    ports: ["8080:8080"]
    volumes: ["./data:/data"]
    environment:
      CONFETTI_PUBLIC_URL: "https://confetti.example.org"
      CONFETTI_DATA_DIR: "/data"
      CONFETTI_MASTER_KEY: "${CONFETTI_MASTER_KEY}"            # openssl rand -base64 32
      CONFETTI_OIDC_ISSUER: "https://id.example.org"
      CONFETTI_OIDC_CLIENT_ID: "${CONFETTI_OIDC_CLIENT_ID}"
      CONFETTI_OIDC_CLIENT_SECRET: "${CONFETTI_OIDC_CLIENT_SECRET}"
      CONFETTI_OIDC_GROUP: "confetti-admins"
```

To build the image from the source instead, clone [the repository](https://github.com/martinjuhasz/confetti) and
replace `image: …` with `build: .`.

The container runs as an unprivileged user (UID 65532); the data directory must be writable for it. Put conf:etti behind a
reverse proxy that terminates TLS (Traefik, Caddy, nginx); the session cookie is `Secure` when the public URL is
`https`. Exposing it to the internet is not required.

## Configuration

| Variable | Meaning | Default |
|---|---|---|
| `CONFETTI_PUBLIC_URL` | Address of the service without a path, e.g. `https://confetti.example.org` | required |
| `CONFETTI_MASTER_KEY` | Key for the stored secrets: 32 bytes in Base64 (`openssl rand -base64 32`) | required |
| `CONFETTI_OIDC_ISSUER` | Issuer URL of the OpenID Connect provider | required |
| `CONFETTI_OIDC_CLIENT_ID` | Client ID | required |
| `CONFETTI_OIDC_CLIENT_SECRET` | Client secret, if the client is confidential. PKCE is always used. | empty |
| `CONFETTI_OIDC_SCOPES` | Requested scopes | `openid profile email groups` |
| `CONFETTI_OIDC_GROUPS_CLAIM` | Claim that holds the groups, used only with `CONFETTI_OIDC_GROUP` | `groups` |
| `CONFETTI_OIDC_GROUP` | If set, only members of this group may sign in. If empty, every account of the provider may. | empty |
| `CONFETTI_LANG` | Language of the interface, install pages and audit entries: `en` or `de` | `en` |
| `CONFETTI_LISTEN` | Address and port | `0.0.0.0:8080` |
| `CONFETTI_DATA_DIR` | Directory for the database | `./data` |
| `CONFETTI_LOG` | Log level, optionally per target: `warn,confetti::audit=info` shows only warnings and the audit trail | `info` |

## Security model

- **Sign-in** is OpenID Connect only (authorization code with PKCE). There are no local accounts and no roles:
  whoever may sign in may do everything. With `CONFETTI_OIDC_GROUP` set, only members of that group get in; everyone
  else is turned away and gets neither a user nor a session. Without it, every account of the provider gets in, so
  set it unless the provider serves only people you trust with all profiles. Group membership is checked at
  sign-in; a running session lasts up to seven days.
- **Devices** never sign in. They reach only the pages behind a link token. Tokens are random, stored as hashes,
  and shown exactly once when the link is created.
- **The master key** comes from the environment and is never written to the database. If it does not match the
  database, the service refuses to start. Without it the stored secrets are lost.
- **API tokens** are created in the interface, shown once and stored as hashes. A token may do everything
  its creator may, except manage tokens. Whoever has one can create links and thereby read every password.
- **Fetching a web clip icon** makes the service request the entered address. Whoever is signed in or has a token
  can thereby make it contact any address it can reach, including your local network. Certificates are not checked
  and no credentials are sent; only a newly encoded image comes back, never the content of a page.
- **Changing requests** from a browser are accepted from the service's own origin only.

## Automation

Everything the interface does is available through a JSON API. Create a token under “API tokens” and hand it to
your script or agent together with the address of the guide, which every instance serves itself:

- `/api/docs`: how conf:etti works, how to handle tokens and passwords, and two complete runs from an empty
  profile to a link. The same text is in [docs/API.md](docs/API.md).
- `/api/openapi.json`: every endpoint with its parameters and responses, generated from the code of the running
  version.

```bash
curl -s https://confetti.example.org/api/docs
curl -s -H "Authorization: Bearer $CONFETTI_TOKEN" https://confetti.example.org/api/profiles
```

A sensible split: the agent builds the profiles, and you enter the passwords in the interface. A payload can
be created without its password and completed later, so the agent never needs to see one.

## Operations

- **Back up** the data directory and, separately, the master key. Either one alone is useless to you; together
  they contain every password.
- The database runs in WAL mode. Copy it while the service is stopped, or include the `-wal` and `-shm` files.
- The running version is shown at the bottom of the page “API tokens”.
- `confetti healthcheck` asks the running service and is wired up as `HEALTHCHECK` in the image.
- Variant values are not part of a version: they are filled in at download time and take effect immediately.

## Development

Requirements: Rust (edition 2024), Node with pnpm, Docker for the mock identity provider.

```bash
docker compose -f compose.dev.yaml up -d          # mock OpenID Connect provider on port 8091
(cd frontend && pnpm install && pnpm run build)   # build the interface (embedded into the binary)
cp .env.example .env                              # once; then put a CONFETTI_MASTER_KEY into .env
set -a; . ./.env; set +a; cargo run               # service on http://localhost:8080
```

The mock provider accepts any name. If you set `CONFETTI_OIDC_GROUP=confetti-admins`, enter `{"groups": ["confetti-admins"]}` in its claims field to get in.

For work on the interface with hot reload, also run `pnpm dev` in `frontend/` and set
`CONFETTI_PUBLIC_URL=http://localhost:5173` in `.env`.

```bash
cargo test
cargo clippy --all-targets -- -D warnings
(cd frontend && pnpm run check)
```

### Layout

| Path | Contents |
|---|---|
| `src/payloads.rs`, `src/payloads/more.rs` | The payload kinds as lists of fields. Form, validation and profile keys all derive from them. Key names follow Apple's [device-management](https://github.com/apple/device-management) schema. |
| `src/render.rs` | Builds the profile from a version. |
| `src/profiles.rs` | Profiles, drafts, versions: storage and API. |
| `src/variants.rs`, `src/diff.rs`, `src/import.rs` | Variants, version comparison, import. |
| `src/delivery.rs` | Links and the install page. |
| `src/auth.rs`, `src/session.rs`, `src/users.rs`, `src/tokens.rs` | OpenID Connect sign-in, sessions and API tokens. |
| `src/openapi.rs` | The guide (`docs/API.md`) and the API description generated from the handlers. |
| `src/crypto.rs` | Encryption of secrets with the master key. |
| `src/i18n.rs`, `src/i18n/` | Translation helper and the German texts of the backend. |
| `frontend/` | SvelteKit single-page app; German texts in `frontend/src/lib/de.ts`. |
| `migrations/` | SQLite schema. |
| `tests/` | Tests through the whole router with an in-memory database. |

### Golden files

`tests/golden/` holds the expected output for two profiles that together contain every payload kind. After an
intended change to the generated profile, run `CONFETTI_UPDATE_GOLDEN=1 cargo test golden`, review the diff and
check the files with `plutil -lint`.

### Adding a text

Write user-facing text in English and pass it through `t("…")` (or `tf("… {name} …", …)` with values) in Rust,
`t('…')` in Svelte. Add the German wording to the table next to it. A missing translation falls back to English.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md); coding agents start with [AGENTS.md](AGENTS.md). Security issues: [SECURITY.md](SECURITY.md).

## License

[GNU Affero General Public License v3.0](LICENSE) only. You may use, change and pass on conf:etti; if you run a
modified conf:etti as a service for others, you have to offer them its source.

conf:etti is not affiliated with Apple. iPhone, iPad and iOS are trademarks of their owners.
