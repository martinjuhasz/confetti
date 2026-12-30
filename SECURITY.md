# Security

conf:etti stores credentials and hands them to devices, so reports about its security are very welcome.

## Reporting

Please report a vulnerability privately through
[GitHub's security advisories](https://github.com/martinjuhasz/confetti/security/advisories/new), not in a
public issue, with a description, the affected version and, if you can, steps to reproduce. Only the latest
version receives fixes.

## What to keep in mind when running conf:etti

- A download link gives the passwords of a profile to whoever holds it. Use short lifetimes and single-use
  links, and revoke links you no longer need.
- Profiles contain passwords in clear text by design of the format. Anyone with the unlocked device and the
  downloaded file can read them.
- An API token is a full admin access without a browser. Create one per purpose and revoke what is unused.
- Keep the master key out of the data directory and out of version control.
- Everyone who may sign in can read every profile and create links for it. Set `CONFETTI_OIDC_GROUP` and keep that
  group small; without it every account of your provider gets in.
