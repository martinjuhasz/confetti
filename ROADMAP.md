# Roadmap

What exists today is described in the [README](README.md) and the [changelog](CHANGELOG.md). Three things are
left; none has a date.

## 1. Signing

Deliver profiles signed, so that iOS shows “Verified” instead of “Not Signed”.

- Sign at download time (variant values are filled in at that point), through `openssl` in the image. A pure-Rust
  attempt with the `cms` crate failed on incompatible generations of the crypto crates.
- Certificate and key are files on the host that conf:etti reads from a configured path. Without them, profiles stay
  unsigned as today.
- iOS shows “Verified” only for a certificate the device trusts. The realistic source for a self-hosted instance
  is the TLS certificate of the instance itself, which means conf:etti needs access to that key and has to follow its
  renewals. A private CA shows “Not Verified” until it is installed and trusted on every device.
- Signing protects against tampering in transit and nothing else: passwords remain in clear text in the file.

## 2. macOS

Configuration profiles are the same format on the Mac, and most payload kinds should install there as they
are. conf:etti has been built for iOS and iPadOS 27 or later only, so the first step is to find out.

- Install existing profiles on a Mac and record per payload kind whether it works: expected for mail, CalDAV,
  CardDAV, calendar subscription, LDAP, Google, Wi-Fi, VPN (IKEv2, IPsec, L2TP), encrypted DNS, certificates,
  fonts and AirPrint; unclear for web clips.
- Mark every kind in the interface as iOS, macOS or both. Cellular (APN) is iOS only; restrictions and the
  passcode policy apply only in part.
- Mac variants where the payload differs: Exchange (EWS instead of ActiveSync) and WireGuard (the Mac app has
  its own identifier).
- An install page that recognises a Mac and shows its steps: download, open the file, confirm in System
  Settings.

## 3. Delivery through MDM (optional, far off)

conf:etti is built for installing profiles by hand and will stay usable that way. This is an idea for later: push a new version to enrolled devices instead of asking someone to install it again.

- A companion container speaks the MDM protocol; conf:etti stays the place where profiles are edited and assigned.
- Enrolment by link or QR code. The enrolment profile asks only for the rights to manage profiles and read
  device information, not to lock or erase.
- Device list with model, OS version, last contact and assigned profiles.
- Assigning a profile installs it; publishing a new version updates every assigned device; removing the
  assignment removes the profile.
- State per device: pending, installed, failed with the error text.
- Commands wait in a queue until the device reaches the server.

**Blocker:** MDM needs an Apple push certificate (APNs). Without an Apple Developer account or a vendor that signs
the request, there is none to be had. Everything else in this list is ordinary work.

## Decided against

- **Readers and roles.** An earlier version let non-admins sign in and download profiles shared with them. It
  was removed: conf:etti is an admin tool, and devices get profiles by link.
- **Overview of outdated links and “renew link”.** A valid link always serves the latest version, and conf:etti
  cannot know what is installed on a device.
- **Expiry dashboard, built-in backups.** Backups belong to the operator of the host, see “Operations” in the
  README.
