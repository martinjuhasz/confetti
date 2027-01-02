# Changelog

## 0.12.4

- Update dependency svelte to ^5.63.1

## 0.12.3

- Let Renovate merge dependency updates once the checks pass
- Update all non-major dependencies
- Update dependency node to v26
- Update rust Docker tag to v1.101
- Update Rust crate sqlx to 0.9.1
- Update dependency typescript to v7

## 0.12.2

- Profiles with mail, calendar or contacts accounts now tell you to remove an older version from the device before
  installing: on the install page, on the page “Publish”, and in the description that iOS shows. When installed over
  the old version, iOS may drop the passwords although the new one contains them. The description changes with the
  next version you publish.

## 0.12.1

- “Fetch icon from URL” prefers an opaque maskable icon from the web app manifest to the touch icon, as Safari
  recommends for web apps. Such icons have a wider margin. Fetch the icon of an existing web clip again to get it.

## 0.12.0

- conf:etti now targets iOS 27. What Apple marks there as deprecated, or as reserved for supervised devices in the
  future, is gone or has been replaced by its successor.
- **Breaking:** encrypted DNS and the passcode policy are written as declarations (`com.apple.declarations`) instead
  of the deprecated payloads. DNS settings need iOS 27. There is no migration: delete DNS and passcode payloads of
  existing drafts and create them again. Older profile files with these payloads are imported as XML.
- Encrypted DNS can exclude Wi-Fi networks (`exclude_ssids`), fall back to the DNS server of the network
  (`failover`), and has a `name` that the device shows.
- The passcode policy always requires a passcode; `force` is gone, and `simple` became `complex` with the opposite
  meaning.
- **Breaking:** 15 restrictions are gone: camera, unlocking with Face ID or Touch ID, unlocking with Apple Watch,
  Handoff, in-app purchases, iCloud Backup, iCloud Keychain, iCloud Photos, Shared Albums, Siri Suggestions from
  the internet, sync while roaming, JavaScript and pop-ups in Safari, app ratings and explicit books.
- New kinds: certificates that the device requests itself from a SCEP or ACME server, usable wherever an identity is,
  and passwords for AirPlay destinations.
- Mail and Exchange: S/MIME signing and encryption, sending only from the Mail app, and no syncing of recent
  addresses. Mail also has “Do not allow moving mail to other accounts”, Mail Drop and an IMAP path prefix.
- Wi-Fi: a proxy, manual or through a PAC file.
- VPN: DNS servers of your own for IKEv2, IPsec and L2TP; for IKEv2, what stays outside when all traffic goes through
  the tunnel; for IPsec with a certificate, automatic connection.
- Automatic connection can be limited to cellular or Wi-Fi, and to certain domains.
- New kind: an IKEv2 VPN for single domains in Safari and for accounts that select it. Choosing single apps would need
  an MDM.
- A web clip without the browser bar can open links to other websites without it as well.
- Font collections (`.ttc`) are no longer accepted, because iOS does not support them in a profile.
- The page “API tokens” shows the version of conf:etti at the bottom.
- On a phone, pages with a table no longer scroll sideways as a whole; only the table does.
- On the overview, the status of a profile always sits below its icons, at the same height on every card.
- Rarely needed fields of a payload are folded away under “Advanced”, which tells how many of them are in use.

## 0.11.1

- A mail account with “Same password as for incoming mail” no longer asks for the password after installation. iOS
  does not use the incoming password from the profile for outgoing mail, so the profile now contains it for both
  servers. Published versions stay as they are: change something in an affected profile, publish it again and
  reinstall it.
- On the overview, the icons of a profile with many payloads no longer cover its status.

## 0.11.0

- A web clip can take its icon from its website: “Fetch icon from URL” looks for touch icons, the web app manifest
  and favicons, and turns PNG, ICO, JPEG, WebP or GIF into a square PNG of at most 180 × 180 pixels. The form shows
  the icon and the host it came from before anything is saved. SVG icons are not supported.
- conf:etti has a touch icon of its own, for the Home Screen and for a web clip that points to it.
- The service itself makes these requests, also to addresses in its local network and without checking
  certificates, so that services with a private CA work. No credentials are sent.
- API: `POST /api/web-clip-icon` does the same for scripts; a field of a payload kind names in `fetch_from` where
  its file can be fetched from.

## 0.10.0

- WireGuard and IKEv2 VPN payloads can now exclude Wi-Fi networks (SSIDs) from automatic connection
  (`on_demand_exclude_ssids`), writing an Apple `OnDemandRules` `Disconnect` rule with `InterfaceTypeMatch: WiFi`
  and `SSIDMatch` ahead of the `Connect` rule.

## 0.9.0

- Every instance describes its own API. `/api/openapi.json` lists every endpoint with its parameters, request
  body and responses; it is generated from the code, so it cannot fall behind. `/api/docs` serves the guide for
  scripts and agents: how conf:etti works, how to handle tokens and passwords, and two complete runs. Both need
  no token.
- The page “API tokens” shows the address of the guide, also next to a token that was just created.
- `docs/API.md` is now that guide and no longer lists the endpoints by hand. Its two runs are covered by a test.
- `AGENTS.md` for coding agents that work on the code.
- A dark scheme. The interface follows the system setting, and a button in the header switches between system,
  light and dark; the choice stays in the browser. In dark the page turns near black, and a card takes a deep
  tone of its group while tiles and the legend keep the light ones.
- The image needs `docs/` at build time. If you build with a Dockerfile of your own, copy it next to `src/`.

## 0.8.0

- A new interface. Profiles are cards in the colour of what they mainly contain, and a profile is worked on in
  three steps: payloads and placeholders, variants, publishing. Variants are a table that saves itself row by
  row; the sign-in page and the API tokens got the same look. Fonts ship with the service.
- Publishing shows what is different before it happens. The history lists the versions with their changes; the
  interface offers the current version as a file, older ones remain available through the API.
- A new profile starts with the name “New profile”, to be typed over. A `.mobileconfig` can be dropped onto the
  overview to import it.
- API: profile summaries carry `kinds`, `variant_count` and `link_count`; payload kinds carry a `group`; a
  payload lists the `placeholders` it uses, also those inside its secrets.
- The interface is light only for now; it no longer follows a dark system setting.

## 0.7.0

- The group is optional. With `CONFETTI_OIDC_GROUP` set, only its members may sign in; without it, every account
  of the provider may. There is no default group any more.
- **Breaking:** `CONFETTI_OIDC_ADMIN_GROUP` is called `CONFETTI_OIDC_GROUP`. The service refuses to start while the
  old variable is set, so that a restricted instance does not open up unnoticed. An instance that relied on the
  default group `confetti-admins` must now set `CONFETTI_OIDC_GROUP=confetti-admins`.

## 0.6.0

- **Breaking:** the project is called conf:etti (was Mopo). Everything that carried the old name changed with it:
  - environment variables: `MOPO_*` is now `CONFETTI_*`;
  - the binary and the crate are `confetti`, the database file is `confetti.sqlite` (rename `mopo.sqlite` to keep the data);
  - API tokens start with `confetti_`; tokens created before stop working, create new ones;
  - the session cookie has a new name, so everybody signs in once more;
  - audit lines are logged under the target `confetti::audit`.

## 0.5.0

- API tokens: created in the interface, sent as `Authorization: Bearer …`. See [docs/API.md](docs/API.md).
- The audit log is no longer stored. Its entries are log lines under the target `mopo::audit`; the page
  `/audit` and `GET /api/audit` are gone.
- **Breaking:** the database schema was started afresh as a single migration. A database of an earlier
  version cannot be opened; start with an empty data directory.

- The code base, interface and documentation are in English. German is available with `MOPO_LANG=de`.
  An existing German instance keeps its language only with that setting.
- Changed addresses: the profile file behind a link is `/p/<token>/profile.mobileconfig` (was `profil.mobileconfig`),
  the audit log lives at `/audit` (was `/protokoll`). Links themselves (`/p/<token>`) are unchanged.

## 0.4.0

- Admins only: sign-in is limited to the admin group; readers, per-profile grants and roles are gone.
  The migration deletes former readers together with their sessions.
- “Persons” are called variants.

## 0.3.0

- Variants: placeholders in a profile and a set of values per variant; links belong to a variant.
- Import of existing `.mobileconfig` files with a round-trip check; anything that fits no form is kept as XML.
- Custom payload (XML).
- Comparison of versions and of the draft with the latest version.

## 0.2.0

- 14 more payload kinds: Exchange, LDAP, Google, 802.1X Wi-Fi, VPN (IKEv2, IPsec, L2TP, WireGuard), encrypted
  DNS, APN, passcode policy, restrictions, font, AirPrint.
- References between payloads (Wi-Fi and VPN to certificates).
- Consent text and automatic removal date on the profile.

## 0.1.0

- Profiles with drafts and immutable versions, encrypted secrets.
- Payload kinds: mail, CalDAV, CardDAV, calendar subscription, Wi-Fi, certificate, identity, web clip.
- Delivery by link with QR code and install page; audit log.
- OpenID Connect sign-in.
