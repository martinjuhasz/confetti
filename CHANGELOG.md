# Changelog

## Unreleased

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
