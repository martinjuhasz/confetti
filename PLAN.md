# Mopo: Projektplan

Stand: 2026-12-29. Arbeitsname „Mopo" (nach dem Projektordner).

## 1. Ziel

Ein selbst gehostetes Webportal, in dem Konfigurationsprofile für iPhone und iPad gepflegt werden:
Mail-, Kalender- und Kontaktkonten samt Passwörtern, WLAN, Zertifikate und weitere Payloads.
Änderungen im Portal sollen auf den Geräten ankommen.

Dafür gibt es zwei gleichwertige Auslieferungswege:

- **Weg A, manuell:** Das Gerät lädt das Profil über einen Link oder QR-Code und installiert es von Hand.
- **Weg B, MDM:** Das Gerät ist ins MDM aufgenommen und bekommt Profile aus der Ferne.

Beide Wege nutzen dieselben Profile, dieselbe Versionierung und dieselbe Rechteverwaltung.
Weg B ist ein zuschaltbares Modul: Ohne Apple-Push-Zertifikat ist das Portal vollständig nutzbar, nur eben über Weg A.

### Nicht im Umfang

- Android, Windows, macOS
- App-Verteilung, Sperren und Löschen von Geräten, Standortabfragen
- Betreute Geräte (Supervised, Apple Business Manager) und die Payloads, die nur dort wirken
- Declarative Device Management (kann später auf Weg B aufsetzen)

## 2. Die zwei Wege im Vergleich

| | Weg A: manuell | Weg B: MDM |
|---|---|---|
| Voraussetzung | keine | Apple-Push-Zertifikat (Apple-ID, signierte Anfrage), jährlich verlängern |
| Erstinstallation | Link in Safari öffnen, in den Einstellungen bestätigen | einmalig Aufnahmeprofil installieren, dasselbe Vorgehen |
| Änderung ausliefern | Nutzer installiert das Profil erneut; es ersetzt das alte | Portal schickt die neue Version, kein Handgriff am Gerät |
| Wissen über den Stand am Gerät | nur „Version X wurde am … heruntergeladen" | bestätigte Installation je Gerät und Version |
| Profil entfernen | Nutzer löscht es selbst | Portal entfernt es; Nutzer kann die Aufnahme jederzeit beenden |
| Passwörter im Profil | Klartext in der Datei, Schutz über den Link | Klartext im Befehl, Transport über die Geräteverbindung |
| Rechte des Portals am Gerät | keine | nur Profile verwalten und Geräteinfo lesen (siehe 5.3) |
| Abhängigkeit von Dritten | keine | Apple-Push-Dienst; für das Zertifikat mdmcert.download oder Developer-Account |

Die Auswahl an Payloads ist auf beiden Wegen praktisch gleich, weil per Link aufgenommene Geräte nicht betreut sind.

## 3. Architektur

```
Browser (Admin)                 iPhone / iPad
        |                        |          |
        | OIDC-Sitzung           | Link/QR  | MDM-Protokoll
        v                        v          v
+---------------------------------------+  +-----------+  +--------+
|  mopo (Rust, ein Container)           |  |  NanoMDM  |  |  SCEP  |
|  - API + eingebettetes Svelte-UI      |->|  (Go)     |  |  (Go)  |
|  - Profile rendern, signieren         |<-|  Webhook  |  |        |
|  - Auslieferung A: Download-Links     |  +-----------+  +--------+
|  - Auslieferung B: Befehle an NanoMDM |      nur mit Modul MDM
|  - SQLite, Secrets verschlüsselt      |
+---------------------------------------+
```

- **Ein Rust-Dienst** enthält die gesamte Fachlogik und liefert das Frontend mit aus.
- **NanoMDM und SCEP als fertige Beistellcontainer** für das MDM-Protokoll und die Gerätezertifikate.
  Ein eigener MDM-Kern in Rust wäre vier bis acht Wochen Mehraufwand ohne zusätzlichen Nutzen.
- **Das MDM-Modul ist optional.** Fehlen die Beistellcontainer oder das Push-Zertifikat, blendet das Portal alles zu Weg B aus.

### Technik

| Bereich | Wahl |
|---|---|
| Backend | Rust, axum, tower-sessions, sqlx mit SQLite |
| Anmeldung | OIDC über die Crate `openidconnect`, gegen den vorhandenen Pocket-ID-Dienst |
| Profile | Crate `plist` zum Erzeugen, `openssl` (CMS) zum Signieren |
| Secrets | XChaCha20-Poly1305, Hauptschlüssel aus einer Variable, nie in der Datenbank |
| Frontend | Svelte 5 mit SvelteKit (statischer Build), per `rust-embed` im Binary |
| Formulare | aus Apples Schema (`apple/device-management`, MIT) erzeugt, mit eigener Ergänzungsschicht |
| Betrieb | Docker-Image, Stack in `winston-stacks`, hinter Traefik |

Die Versionen aus der Recherche werden beim Projektstart einmal gegen die aktuellen Veröffentlichungen geprüft.

## 4. Fachmodell

- **Profil:** Name, Beschreibung, fester Bezeichner (`PayloadIdentifier`), Liste von Payloads.
  Bezeichner und UUIDs bleiben über alle Versionen gleich, damit eine neue Version die alte ersetzt statt daneben zu landen.
- **Payload:** Typ (zum Beispiel CalDAV), Felder als JSON, feste UUID. Geheime Felder liegen getrennt und verschlüsselt.
- **Version:** unveränderlicher Stand eines Profils. Bearbeitet wird ein Entwurf; „Veröffentlichen" erzeugt die nächste Version.
  Erst eine veröffentlichte Version wird ausgeliefert, auf beiden Wegen.
- **Auslieferung:** verbindet ein Profil mit einem Ziel.
  - Weg A: ein Download-Link (Token, Ablaufdatum, widerrufbar).
  - Weg B: eine Zuweisung an ein aufgenommenes Gerät.
- **Gerät:** nur für Weg B; Name, Modell, iOS-Version, Zeitpunkt des letzten Kontakts.
- **Zustand je Auslieferung:** Weg A kennt „zuletzt heruntergeladen: Version, Zeitpunkt"; Weg B kennt „ausstehend, installiert, fehlgeschlagen" je Version.
- **Nutzer und Rechte:** siehe 6.
- **Protokoll:** wer hat wann was geändert, veröffentlicht, heruntergeladen oder zugewiesen. Ohne Passwörter.

Seit Phase 4 gibt es Varianten: ein Profil mit Platzhaltern, je Variante (Person, Gerät, Postfach) eigene Werte.

## 5. Funktionsumfang

### 5.1 Profile pflegen (für beide Wege)

- Profile anlegen, bearbeiten, duplizieren, archivieren.
- Eigene Formulare mit Prüfung für: Mail (IMAP/SMTP), CalDAV, CardDAV, abonnierter Kalender, WLAN, Zertifikate, Web-Clip.
- Allgemeine, aus Apples Schema erzeugte Formulare für die übrigen Payloads, die ohne Betreuung wirken (VPN, Exchange, LDAP, Schriften, AirPrint und weitere).
- Import einer vorhandenen `.mobileconfig` und ein Feld für rohe Payloads, damit nichts am fehlenden Formular scheitert.
- Kennzeichnung je Payload: wirkt nur auf betreuten Geräten, ab iOS 27 abgekündigt (Code-Sperre, DNS-Einstellungen, DNS-Proxy, Relay).
- Passwortfelder sind nur beschreibbar: Nach dem Speichern zeigt das Portal sie nicht mehr an, auch Admins nicht.
- Vergleich zwischen Versionen (ohne Geheimnisse) und Vorschau des erzeugten Profils mit geschwärzten Passwörtern.

### 5.2 Weg A: manuelle Auslieferung

- **Download-Link je Profil** mit Ablaufdatum, wahlweise einmalig nutzbar, jederzeit widerrufbar; dazu ein QR-Code.
- **Anleitungsseite** hinter dem Link: die Schritte am Gerät, der Hinweis auf Safari und auf die Wartezeit bei aktiviertem Schutz für gestohlene Geräte.
- **Aktualisieren:** derselbe Link liefert immer die neueste veröffentlichte Version; erneutes Installieren ersetzt das alte Profil.
- **Versionsstand sichtbar am Gerät:** Die Beschreibung des Profils nennt Version und Datum, sodass man in den Einstellungen sieht, was installiert ist.
- **Signieren:** Profile werden mit einem hinterlegten Zertifikat signiert, wenn eines konfiguriert ist; sonst unsigniert ausgeliefert. Details in 9.

Grenzen, die das Portal offen anzeigt: Es erfährt nicht, ob ein Profil tatsächlich installiert oder wieder gelöscht wurde, und kann kein Profil entfernen.
Wer den Link hat, bekommt die Passwörter im Klartext; deshalb kurze Laufzeiten als Voreinstellung.

### 5.3 Weg B: Auslieferung per MDM

- **Push-Zertifikat verwalten:** hochladen, Ablaufdatum anzeigen, rechtzeitig vor Ablauf warnen, Hinweis auf dieselbe Apple-ID bei der Verlängerung.
- **Aufnahme:** Link oder QR-Code zum Aufnahmeprofil je Gerät; die Aufnahme kann der Nutzer jederzeit in den Einstellungen beenden.
- **Minimale Rechte:** Das Aufnahmeprofil fordert nur an, Profile zu verwalten und Geräteinformationen zu lesen, nicht Sperren oder Löschen.
  OMDM fordert alle Rechte an; das ist der wichtigste inhaltliche Unterschied.
- **Geräteliste** mit Modell, iOS-Version, letztem Kontakt und den zugewiesenen Profilen.
- **Zuweisen und veröffentlichen:** Eine neue Version geht automatisch an alle Geräte, denen das Profil zugewiesen ist.
- **Zustand je Gerät:** ausstehend, installiert, fehlgeschlagen mit Fehlertext; Abgleich mit der Profilliste des Geräts.
- **Entfernen:** Zuweisung lösen entfernt das Profil vom Gerät.
- **Erreichbarkeit:** Befehle bleiben in der Warteschlange, bis das Gerät den Server erreicht; das Portal stößt wartende Geräte regelmäßig erneut an.

### 5.4 Beide Wege für dasselbe Profil

Ein Profil kann gleichzeitig per Link bereitstehen und Geräten zugewiesen sein.
Die Übersicht eines Profils zeigt beide Arten von Auslieferung nebeneinander mit ihrem jeweiligen Stand.

## 6. Anmeldung und Rechte

- **Anmeldung nur über OIDC**, keine lokalen Konten.
- **Nur Admins:** Anmelden darf sich, wer in der Admin-Gruppe des OIDC-Anbieters ist; alle anderen werden abgewiesen.
  Rollen gibt es nicht, jeder angemeldete Nutzer darf alles.
- **Keine Leser (Entscheidung vom 2026-12-30):** Die frühere Rolle „Leser“ mit Freigaben je Profil ist entfernt.
  Aufs Gerät kommt ein Profil nur per Link. Der Preis: Nach einer Änderung braucht jedes Gerät einen neuen Link,
  bis Weg B das aus der Ferne erledigt.
- **Geräte ohne Anmeldung:** nur über Token-Links (Weg A) und die MDM-Endpunkte (Weg B).

## 7. Sicherheit

- Passwörter und Schlüssel liegen verschlüsselt in der Datenbank; der Hauptschlüssel kommt als Variable aus Komodo.
- Passwörter erscheinen nie in Protokollen, Fehlermeldungen oder API-Antworten.
- Download-Links: lange Zufallstoken, in der Datenbank nur als Hash, Ablauf und Widerruf, Abrufe werden protokolliert.
- Die Schnittstelle von NanoMDM ist nur im internen Docker-Netz erreichbar.
- Sicherung: Datenbank, Hauptschlüssel, SCEP-CA und Push-Zertifikat gehören zusammen.
  Geht eines davon verloren, müssen im schlimmsten Fall alle Geräte neu aufgenommen werden. Der Wiederherstellungsweg wird einmal geprobt.

## 8. Betrieb auf winston

- Stack `mopo` in `winston-stacks`, während des Aufbaus ohne Webhook und ohne Renovate.
- **Der Hostname wird vor der ersten Aufnahme festgelegt und bleibt.** Er steht im Aufnahmeprofil; ein Wechsel heißt neu aufnehmen.
- Voreinstellung nur LAN und WireGuard. Für Weg B bedeutet das: Änderungen kommen an, sobald das Gerät zu Hause oder im VPN ist.
- OMDM bleibt bis zum Ende von Phase 7 als Vergleich stehen und wird danach abgebaut.

## 9. Phasen

Die Schätzungen sind meine Einschätzung für konzentrierte Arbeit, keine Messwerte.

| Phase | Inhalt | Ergebnis | Aufwand |
|---|---|---|---|
| 0 | Grundgerüst: Repo, Rust-Dienst, Svelte-UI, SQLite, OIDC-Anmeldung, Rollen, Docker-Image | Anmelden und leere Oberfläche | 1 Woche |
| 1 | Profile: Modell, Versionen, verschlüsselte Geheimnisse, Formulare für Mail, CalDAV, CardDAV, Kalender-Abo, WLAN, Zertifikate, Web-Clip; Erzeugen und Prüfen | Profile pflegen, Datei herunterladen | 1,5 bis 2 Wochen |
| 2 | Weg A: Links, QR-Code, Anleitungsseite, Leser-Freigaben, Signieren, Protokoll | **Erste nutzbare Fassung**, auf winston ausgerollt | 1 Woche |
| 3 | Breite: weitere Profilarten, die ohne MDM und ohne Betreuung gelten (Exchange, LDAP, Google, 802.1X-WLAN, VPN, DNS, APN, Code, Einschränkungen, Schriften, AirPrint); Entfernen zum Datum, Hinweistext bei der Installation | alles, was sich von Hand installieren lässt | 1 bis 1,5 Wochen |
| 4 | Komfort: Varianten (ein Profil mit Platzhaltern, je Variante eigene Werte und eigener Link), Import vorhandener Profile, rohe Payloads, Versionsvergleich | weniger Handarbeit im Alltag | 1,5 bis 2 Wochen |
| 5 | Signieren (über `openssl` im Image, Zertifikat hinterlegt), Übersicht je Profil, welcher Link welche Version geladen hat, mit „veraltet“ und „Link erneuern“, Übersicht ablaufender Links und Zertifikate | keine Warnung „Nicht signiert“ | 1 Woche |
| 6 | Härtung: Sicherung und Wiederherstellung, Webhook und Renovate einschalten | Dauerbetrieb | 0,5 Wochen |
| 7 | Weg B: Beistellcontainer, Push-Zertifikat, Aufnahme mit minimalen Rechten, Geräteliste, Zuweisung, Zustände | Änderungen aus der Ferne | 1,5 bis 2 Wochen |

Stand 2026-12-29: Phasen 0 bis 2 sind fertig und laufen auf winston unter `mopo.juhasz.io`; Installation und
Aktualisierung ohne Dublette sind am iPhone mit einem Web-Clip geprüft.
Phase 3 ist als v0.2.0 veröffentlicht, Phase 4 als v0.3.0. Phase 4 ist lokal geprüft (Tests und Probelauf im Browser),
aber noch nicht am iPhone ausprobiert.
Seit 2026-12-30 heißen „Personen“ Varianten, und Leser samt Rollen sind entfernt (siehe 6).

Die Reihenfolge wurde am 2026-12-29 geändert: Weg B (MDM) steht am Ende, weil er ein Push-Zertifikat braucht und
Weg A schon trägt. Die Phasen 3 bis 6 kommen ohne Zertifikat aus.

Nicht umsetzbar ohne Betreuung oder MDM und deshalb nicht in Phase 3: Kennwort zum Entfernen eines Profils,
Home-Bildschirm-Layout, Inhaltsfilter, App-Installation.

### Prüfung

- Automatisch: erzeugte Profile gegen gespeicherte Sollstände, Prüfung der Pflichtfelder, Rechteprüfung je Rolle, Verschlüsselung.
- Am Gerät, je Phase eine feste Liste: Installieren, Aktualisieren ohne Dublette, Konto funktioniert, Entfernen.
- Für Weg B zusätzlich: Aufnahme, Auslieferung bei Rückkehr ins LAN, Verhalten nach beendeter Aufnahme.

## 10. Risiken

| Risiko | Folge | Umgang |
|---|---|---|
| Kein Push-Zertifikat zu bekommen (mdmcert.download war am 2026-12-28 nicht erreichbar; dessen Bedingungen schließen private Nutzung aus) | Weg B entfällt | Weg A ist vollwertig; Phase 7 erst beginnen, wenn das Zertifikat vorliegt |
| Zertifikat läuft ab oder Apple-ID geht verloren | alle Geräte neu aufnehmen | Warnung im Portal, eigene Apple-ID nur für diesen Zweck |
| Apple erschwert die manuelle Installation weiter | Weg A wird umständlicher | Anleitungsseite aktuell halten; Weg B als Ausgleich |
| iOS 27 kündigt Payloads ab | einzelne Formulare veralten | Kennzeichnung aus dem Schema, kein Aufwand in abgekündigte Typen |
| Signieren mit dem Zertifikat des Hostnamens ist hinter Traefik umständlich | Profile erscheinen als „nicht signiert" | zunächst unsigniert starten, Signatur in Phase 2 klären |
| Schema-Formulare passen nicht zur gewählten SvelteKit-Version (ungeprüft) | Mehraufwand in Phase 3 | in Phase 0 kurz ausprobieren, notfalls eigene schlanke Formularerzeugung |

Noch nicht belegt und beim Bau zu prüfen: der genaue Wert der minimalen Zugriffsrechte im Aufnahmeprofil und das Verhalten des Geräts, wenn der Server beim Push nicht erreichbar ist.

## 11. Offene Entscheidungen

1. **Hostname:** entschieden, `mopo.juhasz.io`.
2. **Push-Zertifikat:** auf mdmcert.download warten oder Developer-Account. Blockiert nur Phase 7.
3. **Signatur der Profile:** Stand Phase 2 unsigniert. Ein Versuch mit der Rust-Crate `cms` scheiterte daran, dass sie
   noch auf der älteren Generation der Krypto-Bibliotheken aufsetzt als der Rest des Projekts. Wege, falls die Warnung
   „Nicht signiert“ stört: `openssl` einbinden (C-Abhängigkeit im Image) oder auf eine passende `cms`-Version warten.
   Offen bleibt auch, woher hinter Traefik ein Zertifikat samt Schlüssel käme.
4. **Erreichbarkeit:** bei LAN und WireGuard bleiben (Empfehlung) oder die Geräte-Endpunkte später öffentlich machen.
5. **Name des Projekts:** „Mopo" oder ein anderer.
