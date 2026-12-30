# Contributing

Thanks for looking into conf:etti. It is a small project; keep changes small and focused too.

## Before you open a pull request

```bash
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
(cd frontend && pnpm run check && pnpm run build)
```

## Conventions

- Code, comments, commit messages and documentation are in English.
- User-facing text goes through the translation helpers and gets a German entry, see “Adding a text” in the
  README.
- A new payload kind is a list of fields in `src/payloads/more.rs`. Take the key names from Apple's
  [device-management](https://github.com/apple/device-management) schema, add the kind to the golden-file test
  and regenerate the golden files.
- A new endpoint gets a doc comment and `#[utoipa::path(…)]` and is registered with `routes!`, so that it appears
  in `/api/openapi.json`. `docs/API.md` explains how the pieces fit together and does not list endpoints.
- Never put real credentials, hostnames of private infrastructure or personal data into tests, examples or
  fixtures. Use `example.org` and made-up names.
- Secrets must not leave the service except inside a downloaded profile. A new endpoint that returns payload
  data needs a test proving that it does not leak them.

## License

Contributions are licensed under the AGPL-3.0, like the rest of the project.
