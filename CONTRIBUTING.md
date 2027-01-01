# Contributing

Thanks for looking into conf:etti. It is a small project; keep changes small and focused too.

## Before you open a pull request

CI runs these:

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

## Pull requests

GitHub is a mirror of the maintainer's Forgejo, and the mirror overwrites it. Pull requests are therefore not
merged with the button on GitHub: the maintainer merges them locally and pushes the result to Forgejo.

Renovate keeps the dependencies up to date there (`renovate.json`). It merges every update by itself, major
versions included, once `.forgejo/workflows/ci.yml` passes: the checks above, and an image that builds and starts.

## Releases

Merged dependency updates are released by themselves: every night `.forgejo/workflows/release.yml`
tags a patch version on Forgejo. If changes by people are waiting on `main` as well, it leaves the
release to them. Everything else is released by hand:

1. Bump `version` in `Cargo.toml`, run `cargo check`, and add a section to `CHANGELOG.md`.
2. Tag the commit on `main` with `v<version>` and push the tag to the maintainer's Forgejo, which mirrors it to
   GitHub.
3. The release workflow builds the images for amd64 and arm64 and publishes the GitHub release.

## License

Contributions are licensed under the AGPL-3.0, like the rest of the project.
