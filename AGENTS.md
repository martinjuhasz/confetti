# Working on conf:etti

conf:etti is a self-hosted portal that builds iOS configuration profiles (`.mobileconfig`): a Rust service
(axum, SQLite through sqlx) with a SvelteKit interface compiled into the binary. The README explains what it is
for; this file is for changing the code.

To *use* a running instance from a script or an agent, read [docs/API.md](docs/API.md) instead. Every instance
serves it at `/api/docs`, next to the generated `/api/openapi.json`.

## Checks

Run all of them before calling a change done:

```bash
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
(cd frontend && pnpm run check && pnpm run build)
```

The interface is embedded at build time: after a change in `frontend/`, run `pnpm run build` and restart the
service to see it. `cargo build` fails without `frontend/build`.

## Where things are

| Path | Contents |
|---|---|
| `src/payloads.rs`, `src/payloads/more.rs` | The payload kinds as lists of fields. Form, validation and profile keys derive from them. |
| `src/profiles.rs` | Profiles, drafts, versions. |
| `src/variants.rs`, `src/diff.rs`, `src/import.rs`, `src/delivery.rs` | Placeholders and variants, comparison, import, links and the install page. |
| `src/openapi.rs` | Serves the guide and the generated API description. |
| `src/auth.rs`, `src/session.rs`, `src/tokens.rs` | Sign-in, sessions, API tokens. |
| `tests/` | Tests through the whole router with an in-memory database; `tests/common` has the helpers. |
| `frontend/src/routes/` | Overview, tokens, and a profile in three steps: `profile/[id]` (payloads and placeholders), `variants`, `publish`, plus `settings`. |
| `frontend/src/lib/` | Shared components; `ui/` for small building blocks, `groups.ts` for colour and icon per payload group, `de.ts` for the German texts. |

## Rules

- **Language.** Code, comments, commit messages and documentation are in English. The display name is always
  lower case: conf:etti.
- **Texts.** Every text a person sees goes through `t("…")` / `tf(…)` in Rust and `t('…')` in Svelte, written
  in English, with a German entry in `src/i18n/` or `frontend/src/lib/de.ts`.
- **Secrets.** A stored secret leaves the service only inside a downloaded profile. An endpoint that returns
  payload or variant data needs a test proving that it does not leak one.
- **Examples and fixtures.** No real credentials, private hostnames or personal data. Use `example.org` and
  made-up names.
- **A new endpoint** gets a doc comment and `#[utoipa::path(…)]` and is registered with `routes!` in its
  module's `routes()`. That puts it into `/api/openapi.json`; a plain `.route(…)` would leave it out. Its doc
  comment is what a user of the API reads. Types in requests and responses derive `utoipa::ToSchema`. Do not
  list endpoints in `docs/API.md`: it explains how the pieces fit together, and a test checks that every
  endpoint it mentions exists.
- **A new payload kind** is a list of fields in `src/payloads/more.rs`, with key names from Apple's
  [device-management](https://github.com/apple/device-management) schema. What most people never touch gets
  `.advanced()`. Add it to the golden-file test and regenerate with `CONFETTI_UPDATE_GOLDEN=1 cargo test
  golden`.
- **A change users notice** gets an entry in `CHANGELOG.md`; the version is in `Cargo.toml`.

## Running it locally

See “Development” in the README. `compose.dev.yaml` starts a mock OpenID Connect provider that accepts any
name. The master key comes from the environment (`.env`, not committed); never write one into a file that is
committed.
