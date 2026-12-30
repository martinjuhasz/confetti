# API

Everything the interface does goes through this JSON API, so a script or an agent can do the same: create
profiles, fill them, publish versions and hand out links.

## Access

Create a token in the interface under **API tokens** and send it with every request:

```
Authorization: Bearer confetti_…
```

- A token may do everything its creator may, except list, create or revoke tokens.
- It is shown once. conf:etti stores only its hash.
- It does not expire; revoke it in the interface when it is no longer needed.
- Whoever has a token can create links and thereby read every stored password. Treat it like one.

Requests and responses are JSON. The base path is `/api`.

```bash
export CONFETTI=https://confetti.example.org
export CONFETTI_TOKEN=…   # from your secret store, not from a file in a repository

curl -s -H "Authorization: Bearer $CONFETTI_TOKEN" "$CONFETTI/api/me"
```

`GET /api/meta` needs no token and returns `{"lang": "en", "version": "…"}`; `GET /healthz` answers `ok`.

## Errors

| Status | Meaning |
|---|---|
| 401 | No token or session, or the token is wrong or revoked |
| 403 | A token tried to manage tokens |
| 404 | No such profile, payload, variant, version or link |
| 409 | Does not fit the current state, e.g. publishing an unchanged draft |
| 422 | Invalid input |

The body is `{"error": "…", "message": "…"}`. With 422 it also carries `fields`, one entry per problem:

```json
{ "error": "invalid", "message": "Please check the marked fields.",
  "fields": [{ "field": "ssid", "message": "Required field." }] }
```

Messages are in the language of the instance; `error` and `field` are stable.

## Payload kinds: the field reference

`GET /api/payload-kinds` describes every kind conf:etti has a form for: its `id`, its `group` (`accounts`,
`network`, `certificates`, `device` or `other`), and per field the `key`, the
input type with its options or limits, whether it is required, its default and the condition under which it
applies (`show_if`). This is the reference for what `fields` and `secrets` of a payload may contain. Read it
instead of guessing: it is generated from the same definitions that validate the input.

Fields of input type `secret` (and files marked secret) go into `secrets`, everything else into `fields`.

## A complete run

```bash
auth=(-H "Authorization: Bearer $CONFETTI_TOKEN" -H "Content-Type: application/json")

# 1. A profile. The response is the whole profile; .id is needed below.
curl -s "${auth[@]}" -d '{"name": "Family mail"}' "$CONFETTI/api/profiles"

# 2. A payload. Passwords go into "secrets" and are never returned.
curl -s "${auth[@]}" "$CONFETTI/api/profiles/1/payloads" -d '{
  "kind": "wifi",
  "fields": { "ssid": "Example Net", "encryption": "WPA2" },
  "secrets": { "password": "…" }
}'

# 3. Publish the draft as the next version.
curl -s "${auth[@]}" -d '{"note": "first version"}' "$CONFETTI/api/profiles/1/publish"

# 4. A link for a device, valid for 24 hours. The URL is in the response and nowhere else.
curl -s "${auth[@]}" -d '{"label": "Robin’s iPhone", "hours": 24}' "$CONFETTI/api/profiles/1/links"
```

Do not put real passwords on a command line or into a file that is committed. Read them from a secret
store, or leave them out and enter them in the interface: a payload can be created without its password and
completed later.

## Endpoints

### Profiles

| Method and path | Purpose |
|---|---|
| `GET /profiles` | All profiles, as summaries. Each names the `kinds` of its payloads and counts its variants (`variant_count`) and the links that still deliver (`link_count`) |
| `POST /profiles` | Create. Body: `name`, optional `description`, `organization`, `consent_text`, `removal_date` (`YYYY-MM-DD`) |
| `GET /profiles/{id}` | The profile: general settings, draft payloads, placeholders, variants, versions. Each payload lists the `placeholders` it uses, also those inside its secrets |
| `PUT /profiles/{id}` | Change the general settings (same body as create) |
| `DELETE /profiles/{id}` | Delete. Only while nothing has been published |
| `POST /profiles/{id}/archive` | Archive a published profile; its links stop working |
| `POST /profiles/{id}/duplicate` | Copy the draft, passwords included, into a new profile |
| `POST /profiles/import` | Import a `.mobileconfig`. Body: `{"file": {"name": "…", "data": "<Base64>"}}` |

Responses that change a profile return the whole profile, so there is no need to read it again.

### Payloads of the draft

| Method and path | Purpose |
|---|---|
| `POST /profiles/{id}/payloads` | Add. Body: `kind`, `fields`, `secrets` |
| `PUT /profiles/{id}/payloads/{payload_id}` | Replace `fields`. In `secrets`, a value sets it, `null` deletes it, an absent key keeps what is stored |
| `DELETE /profiles/{id}/payloads/{payload_id}` | Remove |
| `GET /profiles/{id}/preview` | The draft as a profile, with secrets blacked out |

In a returned payload, `secrets` is the list of names that are set, never their values.

The kind `raw` takes any payload conf:etti has no form for: `fields.name` and the XML `<dict>` of the payload in
`secrets.xml`.

### Versions

| Method and path | Purpose |
|---|---|
| `POST /profiles/{id}/publish` | Turn the draft into the next version. Body: optional `note` |
| `GET /profiles/{id}/versions/{number}/preview` | A version as a profile, secrets blacked out |
| `GET /profiles/{id}/versions/{number}/download` | The real `.mobileconfig`, **with passwords**. `?variant={variant_id}` for a profile with placeholders |
| `GET /profiles/{id}/diff?to={number}&from={number}` | What changed. Leave out `to` for the draft, `from` for the version before |

### Placeholders and variants

One profile in several forms. Write `{{key}}` into text and password fields and give every variant its values.

| Method and path | Purpose |
|---|---|
| `PUT /profiles/{id}/variables` | Define the placeholders. Body: `{"variables": [{"key": "user", "label": "User name", "secret": false}]}` |
| `POST /profiles/{id}/variants` | Create. Body: `name`, `values` for ordinary placeholders, `secrets` for secret ones |
| `PUT /profiles/{id}/variants/{variant_id}` | Change, with the same rules for `secrets` as for payloads |
| `DELETE /profiles/{id}/variants/{variant_id}` | Remove, together with its links |

Values are not part of a version: a changed value takes effect with the next download.

### Links

| Method and path | Purpose |
|---|---|
| `GET /profiles/{id}/links` | The links with their state and use, without their URLs |
| `POST /profiles/{id}/links` | Create. Body: `label`, `hours` (1, 24, 168 or 720), optional `single_use`, and `variant_id` if the profile has placeholders |
| `DELETE /profiles/{id}/links/{link_id}` | Revoke |

Creating returns `url` (the install page for the device) and `qr_svg`. conf:etti stores only the hash of the
token in the URL, so keep the URL if you need it again; otherwise create a new link.

A link always delivers the latest published version. Publishing again does not require a new link.

## Audit trail

conf:etti does not store who did what. Every change, publication, link and download is one log line at level
`info` under the target `confetti::audit`, naming the actor (for a token: `API token “name”`) and the profile.
To see only these lines: `CONFETTI_LOG=warn,confetti::audit=info`.
