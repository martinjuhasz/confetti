# Driving conf:etti from a script or an agent

Everything the interface does goes through a JSON API, so a script or an agent can do the same: create
profiles, fill them, publish versions and hand out links.

Every instance serves two documents, both without a token:

- `/api/docs`: this guide.
- `/api/openapi.json`: every endpoint with its parameters, request body and responses, as OpenAPI. It is
  generated from the code of the running version, so it is the reference. This guide explains how the pieces
  fit together and does not repeat it.

## How conf:etti works

- A **profile** is what a device installs: a named set of payloads.
- A **payload** is one thing the profile sets up: a mail account, a Wi-Fi network, a certificate. Its **kind**
  decides which fields it has.
- You always edit the **draft** of a profile. **Publishing** turns the draft into the next **version**, which
  never changes again. Devices only ever get a published version.
- A **link** is how a version reaches a device: a URL, also as a QR code, that expires. It always delivers the
  latest version, so publishing again needs no new link.
- A **placeholder**, written `{{key}}` in a text or password field, makes one profile serve several people
  or devices. Each **variant** holds one set of values, and each link belongs to one variant.

conf:etti is not an MDM. It cannot push anything to a device and does not learn whether a profile was
installed, only that a link was used.

## Access

A person creates a token in the interface under **API tokens**. Send it with every request:

```
Authorization: Bearer confetti_…
```

- A token may do everything its creator may, except list, create or revoke tokens.
- It is shown once; conf:etti stores only its hash. It does not expire until someone revokes it.
- `GET /api/me` answers with the user behind the token and suits as a test of the connection.
- `GET /api/meta` needs no token and returns language and version; `GET /healthz` answers `ok`.

```bash
export CONFETTI=https://confetti.example.org
export CONFETTI_TOKEN=…   # from your secret store, not from a file in a repository

curl -s -H "Authorization: Bearer $CONFETTI_TOKEN" "$CONFETTI/api/me"
```

## Handling secrets

- **A token is as good as every stored password.** Whoever has one can create a link or download a version
  and read the passwords in the file. Keep it in a secret store, never in a repository, a log or a chat.
- **A link is a secret too.** Its URL delivers the profile with passwords in clear text to anyone who opens
  it. Hand it only to the person it is for, and prefer a short lifetime.
- **The API never returns a stored secret.** A payload or variant lists the names of the secrets that are
  set, never their values.
- **Do not put real passwords on a command line** or into a file that is committed.
- **An agent does not need to see a password at all.** A payload or a variant can be created without its
  secrets and completed by a person in the interface. That is the recommended split: the agent builds the
  profile, the person enters the passwords.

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

`error` and `field` are stable; `message` is for a person and in the language of the instance. On a 409 the
`message` says what is in the way, for example which payload is incomplete.

## What a payload may contain

The fields depend on the kind, so the OpenAPI document describes `fields` and `secrets` only as objects.
Their content comes from `GET /api/payload-kinds`: per kind its `id` and, per field, the `key`, the input type
with its options or limits, whether it is required, its default and the condition under which it applies
(`show_if`). Read it instead of guessing: it is generated from the same definitions that validate the input.

- Fields of input type `secret`, and files marked secret, go into `secrets`; everything else into `fields`.
- When changing a payload or a variant, a value in `secrets` sets it, `null` deletes it, and an absent key
  keeps what is stored.
- The kind `raw` takes any payload conf:etti has no form for: a name in `fields.name` and the XML `<dict>` of
  the payload in `secrets.xml`.

A web clip without an icon shows as a white tile, because iOS does not reliably load one itself.
`POST /api/web-clip-icon` with `{"url": "…"}` finds the icon of a website; use `name` and `data` of the answer as
`fields.icon`. If the host in `source` is not the one you asked for, the address may lead to a sign-in page and
the icon belongs to that.

Requests that change a profile answer with the whole profile, so there is no need to read it again.

## A complete run

```bash
auth=(-H "Authorization: Bearer $CONFETTI_TOKEN" -H "Content-Type: application/json")

# 1. A profile. The response is the whole profile; .id is needed below.
curl -s "${auth[@]}" -d '{"name": "Home Wi-Fi"}' "$CONFETTI/api/profiles"

# 2. A payload, here without its password: a person adds it in the interface.
curl -s "${auth[@]}" "$CONFETTI/api/profiles/1/payloads" -d '{
  "kind": "wifi",
  "fields": { "ssid": "Example Net", "encryption": "WPA2" }
}'

# 3. Once the password is set (payloads[].secrets then lists "password"): publish the draft.
curl -s "${auth[@]}" -d '{"note": "first version"}' "$CONFETTI/api/profiles/1/publish"

# 4. A link for a device, valid for 24 hours. The URL is in the response and nowhere else.
curl -s "${auth[@]}" -d '{"label": "Robin’s iPhone", "hours": 24}' "$CONFETTI/api/profiles/1/links"
```

Publishing does not wait for an optional password: a Wi-Fi payload without one is published as it is. Check
`payloads[].secrets` in the profile before publishing. Where a required value is missing, publishing answers
409 and the `message` names the payload.

## One profile for several people

```bash
# 1. Define the placeholders. The list replaces the existing one.
curl -s "${auth[@]}" -X PUT "$CONFETTI/api/profiles/2/variables" -d '{"variables": [
  { "key": "email",    "label": "E-mail address", "secret": false },
  { "key": "password", "label": "Password",       "secret": true }
]}'

# 2. Use them in a payload. A placeholder is ordinary text in a field; here the password field
#    refers to the secret placeholder.
curl -s "${auth[@]}" "$CONFETTI/api/profiles/2/payloads" -d '{
  "kind": "caldav",
  "fields": { "description": "Calendar", "host": "cal.example.org", "username": "{{email}}" },
  "secrets": { "password": "{{password}}" }
}'

# 3. One variant per person. The secret value can stay out; a person enters it in the interface.
curl -s "${auth[@]}" "$CONFETTI/api/profiles/2/variants" -d '{
  "name": "Robin", "values": { "email": "robin@example.org" }
}'

# 4. Publish, then one link per complete variant. .variants[].id comes from the profile.
curl -s "${auth[@]}" -d '{}' "$CONFETTI/api/profiles/2/publish"
curl -s "${auth[@]}" -d '{"label": "Robin", "hours": 24, "variant_id": 1}' "$CONFETTI/api/profiles/2/links"
```

- A payload must not use a placeholder that is not defined; publishing answers 409 otherwise.
- `variants[].complete` in the profile says whether a variant has a value for every placeholder. A link can
  only be created for a complete variant; otherwise creating answers 409 and names the missing value.
- Values are not part of a version: a changed value takes effect with the next download, without publishing.

## Audit trail

conf:etti does not store who did what. Every change, publication, link and download is one log line at level
`info` under the target `confetti::audit`, naming the actor (for a token: `API token “name”`) and the profile.
To see only these lines: `CONFETTI_LOG=warn,confetti::audit=info`.
