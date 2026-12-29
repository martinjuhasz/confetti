# Mopo

Portal für iOS-Konfigurationsprofile: Profile pflegen und per Link oder per MDM auf iPhone und iPad bringen.
Ziel, Umfang und Phasen stehen in [PLAN.md](PLAN.md). Stand: Phase 4 (Profile pflegen und veröffentlichen, Auslieferung per Link, Protokoll, 22 Profilarten, rohe Payloads, Import, Versionsvergleich, Varianten). Mopo ist ein reines Admin-Werkzeug: Rollen und Leser gibt es nicht.

## Aufbau

- `src/`: Rust-Dienst (axum, SQLite über sqlx). Liefert die JSON-Schnittstelle unter `/api`, die Anmeldung unter `/auth` und die eingebettete Oberfläche.
  - `payloads.rs` und `payloads/more.rs`: die Payload-Arten als Feldlisten. Daraus entstehen Formular, Prüfung und die Schlüssel im Profil.
  - `render.rs`: erzeugt die `.mobileconfig`. `profiles.rs`: Ablage und Schnittstelle. `crypto.rs`: Verschlüsselung.
  - `delivery.rs`: Download-Links und Anleitungsseite. `audit.rs`: Protokoll.
- `migrations/`: Datenbankschema, wird beim Start angewendet.
- `frontend/`: Oberfläche (Svelte 5, SvelteKit als reine Browser-Anwendung). Der Build landet in `frontend/build` und wird ins Binary eingebettet.
- `tests/`: Tests über die ganze Router-Kette mit einer Datenbank im Arbeitsspeicher.

## Anmeldung

Anmeldung nur über OpenID Connect (Authorization Code mit PKCE). Hinein kommt nur, wer in der Gruppe aus
`MOPO_OIDC_ADMIN_GROUP` (Voreinstellung `mopo-admins`) ist; alle anderen werden abgewiesen und bekommen weder Nutzer
noch Sitzung. Jeder angemeldete Nutzer darf alles. Geprüft wird bei der Anmeldung: Wer die Gruppe verliert, behält
eine laufende Sitzung bis zu ihrem Ablauf (höchstens sieben Tage).

## Profile, Versionen und Geheimnisse

- Bearbeitet wird der Entwurf eines Profils. „Veröffentlichen“ erzeugt die nächste, unveränderliche Version;
  nur Versionen lassen sich laden. Bezeichner und UUIDs bleiben gleich, damit eine neue Version am Gerät die alte ersetzt.
- Unterstützte Arten, alle ohne MDM und ohne Betreuung installierbar:
  - Konten: Mail, CalDAV, CardDAV, Kalender-Abo, Exchange, LDAP, Google.
  - Netz: WLAN (gemeinsames Passwort oder 802.1X), VPN (IKEv2, IPsec, L2TP, WireGuard), verschlüsseltes DNS, Mobilfunk-APN.
  - Zertifikate: Zertifikat, Identität (PKCS#12). WLAN und VPN verweisen darauf; beim Duplizieren ziehen die Verweise mit.
  - Gerät: Web-Clip, Code-Richtlinie, Einschränkungen (der unbetreut gültige Teil), Schrift, AirPrint-Drucker.
  Die Schlüsselnamen folgen Apples Schema (`apple/device-management`, Stand Dezember 2026).
- Am Profil selbst: Hinweistext vor der Installation (`ConsentText`) und ein Tag, an dem das Gerät das Profil
  von selbst entfernt (`RemovalDate`).
- Eigener Payload (XML): für alles, wofür es kein Formular gibt. Das `<dict>` eines Payloads wird unverändert
  übernommen und wie ein Passwort verschlüsselt gespeichert; Kennung und UUID setzt Mopo.
- Import: Eine vorhandene `.mobileconfig` (auch signiert, nicht verschlüsselt) wird zum Entwurf. Jeder Inhalt landet
  im passenden Formular, wenn die Gegenprobe stimmt: Aus dem Übernommenen muss wieder jeder Schlüssel des Originals
  mit demselben Wert entstehen. Sonst bleibt er unverändert als XML erhalten. Kennung und UUIDs des Originals
  bleiben, wenn sie frei sind; dann ersetzt eine Version aus Mopo am Gerät das bisherige Profil.
- Versionsvergleich: was sich zwischen zwei Versionen oder seit der letzten Version im Entwurf geändert hat.
  Bei Passwörtern steht nur, dass sie sich geändert haben (erkannt an einem Prüfwert mit dem Hauptschlüssel).
- Varianten: Platzhalter wie `{{benutzer}}` in Textfeldern und Passwörtern, dazu je Variante eigene Werte
  (geheime verschlüsselt). Eine Variante ist zum Beispiel eine Person oder ein Gerät. Jeder Link gehört dann zu
  einer Variante. Die Werte sind nicht Teil der
  Version: Sie werden beim Laden eingesetzt und gelten sofort, ohne neue Version.
- Passwörter und geheime Dateien liegen mit XChaCha20-Poly1305 verschlüsselt in der Datenbank, ebenso die fertige
  Datei jeder Version. Die Schnittstelle gibt sie nie aus; sie stehen nur in der geladenen `.mobileconfig`.
- Der Schlüssel kommt aus `MOPO_MASTER_KEY`. Ohne ihn sind die gespeicherten Passwörter verloren; er gehört
  zusammen mit der Datenbank gesichert, aber getrennt von ihr aufbewahrt. Passt er nicht zur Datenbank, startet der Dienst nicht.

## Auslieferung (Weg A)

- **Link:** Ein Admin legt je Profil Links an (Laufzeit 1 Stunde bis 30 Tage, wahlweise nur ein Abruf, widerrufbar).
  `/p/<token>` zeigt eine Anleitungsseite ohne Anmeldung, `/p/<token>/profil.mobileconfig` liefert die neueste
  veröffentlichte Version. Adresse und QR-Code gibt es nur beim Anlegen; gespeichert wird der Hash des Tokens.
  Wer den Link hat, bekommt die Passwörter im Klartext.
- **Protokoll:** Änderungen, Veröffentlichungen, Links und Abrufe, ohne Passwörter und ohne Link-Token.
- **Grenzen:** Das Portal erfährt nicht, ob ein Profil installiert oder gelöscht wurde. Profile werden unsigniert
  ausgeliefert; iOS zeigt sie als „Nicht signiert“ an.

## Einstellungen

| Variable | Bedeutung | Voreinstellung |
|---|---|---|
| `MOPO_PUBLIC_URL` | Adresse des Dienstes ohne Pfad, z. B. `https://mopo.example.org` | Pflicht |
| `MOPO_MASTER_KEY` | Schlüssel für die Geheimnisse: 32 Bytes in Base64, erzeugt mit `openssl rand -base64 32` | Pflicht |
| `MOPO_OIDC_ISSUER` | Aussteller des OIDC-Anbieters | Pflicht |
| `MOPO_OIDC_CLIENT_ID` | Client-ID | Pflicht |
| `MOPO_OIDC_CLIENT_SECRET` | Client-Secret, falls der Client vertraulich ist | leer |
| `MOPO_OIDC_SCOPES` | angefragte Scopes | `openid profile email groups` |
| `MOPO_OIDC_GROUPS_CLAIM` | Claim mit den Gruppen | `groups` |
| `MOPO_OIDC_ADMIN_GROUP` | Gruppe, deren Mitglieder sich anmelden dürfen | `mopo-admins` |
| `MOPO_LISTEN` | Adresse und Port | `0.0.0.0:8080` |
| `MOPO_DATA_DIR` | Ordner für die Datenbank | `./data` |
| `MOPO_LOG` | Log-Stufe | `info` |

Beim OIDC-Anbieter als Rückkehradresse eintragen: `<MOPO_PUBLIC_URL>/auth/callback`.

## Entwickeln

Voraussetzungen: Rust, Node mit pnpm, Docker für den Test-Anmeldedienst.

```bash
docker compose -f compose.dev.yaml up -d          # Test-Anmeldedienst auf Port 8091
(cd frontend && pnpm install && pnpm run build)   # Oberfläche bauen
cp .env.example .env                              # einmalig; dann MOPO_MASTER_KEY in .env eintragen
set -a; . ./.env; set +a; cargo run               # Dienst auf http://localhost:8080
```

Am Test-Anmeldedienst gilt jeder Name. Für den Zugang im Feld für Claims `{"groups": ["mopo-admins"]}` angeben.

Für Arbeit an der Oberfläche mit automatischem Neuladen zusätzlich `pnpm dev` in `frontend/` starten und in
`.env` `MOPO_PUBLIC_URL=http://localhost:5173` setzen.

## Prüfen

`tests/golden/alle-arten.mobileconfig` und `tests/golden/neue-arten.mobileconfig` sind die Sollstände zweier Profile, die zusammen alle Arten enthalten. Nach einer gewollten Änderung
an der Erzeugung: `MOPO_UPDATE_GOLDEN=1 cargo test sollstand`, die Datei durchsehen und mit `plutil -lint` prüfen.

```bash
cargo test
cargo clippy --all-targets -- -D warnings
(cd frontend && pnpm run check)
```

## Image

```bash
docker build -t mopo .
```

Das Image läuft als UID 65532 ohne Shell, schreibt nur nach `/data` und bringt einen Healthcheck mit.
