//! German texts of `payloads.rs`: the shared categories, the first payload kinds and the validation messages.

pub(super) const DE: &[(&str, &str)] = &[
    // Categories (shared with `payloads/more.rs`).
    ("Accounts", "Konten"),
    ("Network", "Netz"),
    ("Certificates", "Zertifikate"),
    ("Device", "Gerät"),
    ("Other", "Sonstiges"),
    // Shared by several kinds.
    ("Label", "Bezeichnung"),
    ("User name", "Benutzername"),
    ("Password", "Passwort"),
    (
        "Encrypted connection (TLS)",
        "Verschlüsselte Verbindung (TLS)",
    ),
    (
        "Leave empty to have the device ask for it during setup.",
        "Leer lassen, damit das Gerät bei der Einrichtung danach fragt.",
    ),
    (
        "Server name only, without https:// and without a path.",
        "Nur der Servername, ohne https:// und ohne Pfad.",
    ),
    // Mail.
    ("Mail account", "Mail-Konto"),
    ("Display name", "Angezeigter Name"),
    ("Shown as the sender.", "Erscheint als Absender."),
    ("Email address", "E-Mail-Adresse"),
    ("Account type", "Kontotyp"),
    ("Incoming mail", "Posteingang"),
    ("Outgoing mail", "Postausgang"),
    ("Sign-in", "Anmeldung"),
    ("None", "Keine"),
    (
        "Same password as for incoming mail",
        "Gleiches Passwort wie beim Posteingang",
    ),
    // CalDAV, CardDAV, calendar subscription.
    ("Calendar (CalDAV)", "Kalender (CalDAV)"),
    ("Contacts (CardDAV)", "Kontakte (CardDAV)"),
    (
        "Leave empty for the default port.",
        "Leer lassen für den Standardport.",
    ),
    ("Principal URL", "Principal-URL"),
    (
        "Only needed if the server does not announce it itself.",
        "Nur nötig, wenn der Server sie nicht selbst mitteilt.",
    ),
    ("Calendar subscription", "Kalender-Abo"),
    ("Calendar address", "Adresse des Kalenders"),
    (
        "Full address of the .ics file.",
        "Vollständige Adresse der .ics-Datei.",
    ),
    // Wi-Fi.
    ("Wi-Fi", "WLAN"),
    (
        "For networks with a shared password. For company Wi-Fi with a sign-in per user \
         there is the kind “Wi-Fi with sign-in (802.1X)”.",
        "Für Netze mit einem gemeinsamen Passwort. Für Firmen-WLAN mit Anmeldung je Nutzer \
         gibt es die Art „WLAN mit Anmeldung (802.1X)“.",
    ),
    ("Network name (SSID)", "Netzwerkname (SSID)"),
    ("Security", "Sicherheit"),
    ("Automatic", "Automatisch"),
    ("Open, no password", "Offen, ohne Passwort"),
    (
        "8 to 63 characters. Leave empty to have the device ask for it.",
        "8 bis 63 Zeichen. Leer lassen, damit das Gerät danach fragt.",
    ),
    ("Join automatically", "Automatisch verbinden"),
    ("Hidden network", "Verstecktes Netz"),
    (
        "Turn off private Wi-Fi address",
        "Private WLAN-Adresse abschalten",
    ),
    (
        "Only needed if the network recognises devices by their fixed address.",
        "Nur nötig, wenn das Netz Geräte an ihrer festen Adresse erkennt.",
    ),
    // Certificate and identity.
    ("Certificate", "Zertifikat"),
    (
        "With a manually installed profile, a root certificate must additionally be trusted \
         on the device: Settings, General, About, Certificate Trust Settings.",
        "Bei einem von Hand installierten Profil muss man einem Stammzertifikat am Gerät \
         zusätzlich vertrauen: Einstellungen, Allgemein, Info, Zertifikatsvertrauenseinstellungen.",
    ),
    ("Kind", "Art"),
    ("Root certificate (CA)", "Stammzertifikat (CA)"),
    (
        "Intermediate or single certificate",
        "Zwischen- oder Einzelzertifikat",
    ),
    ("Certificate file", "Zertifikatsdatei"),
    (
        "DER or PEM, without a private key.",
        "DER oder PEM, ohne privaten Schlüssel.",
    ),
    (
        "Identity (certificate with key)",
        "Identität (Zertifikat mit Schlüssel)",
    ),
    ("PKCS#12 file", "PKCS#12-Datei"),
    ("Password of the file", "Passwort der Datei"),
    // Web clip.
    ("Web clip", "Web-Clip"),
    ("Name on the Home Screen", "Name auf dem Home-Bildschirm"),
    ("Address", "Adresse"),
    ("Icon", "Symbol"),
    (
        "PNG, ideally square. Without an icon the device shows a white tile.",
        "PNG, am besten quadratisch. Ohne Symbol zeigt das Gerät ein weißes Feld.",
    ),
    (
        "The address contains a placeholder. Choose an icon as a file instead.",
        "Die Adresse enthält einen Platzhalter. Bitte das Symbol stattdessen als Datei wählen.",
    ),
    (
        "The service cannot reach this address.",
        "Der Dienst kann diese Adresse nicht erreichen.",
    ),
    (
        "No usable icon found at this address. PNG, ICO, JPEG, WebP and GIF work, SVG does not.",
        "Unter dieser Adresse wurde kein brauchbares Symbol gefunden. PNG, ICO, JPEG, WebP und GIF gehen, SVG nicht.",
    ),
    (
        "May be removed on the device",
        "Darf am Gerät gelöscht werden",
    ),
    ("Open without the browser bar", "Ohne Browserleiste öffnen"),
    // Validation.
    (
        "The selected payload no longer belongs to this profile.",
        "Der gewählte Inhalt gehört nicht mehr zu diesem Profil.",
    ),
    ("Yes or no expected.", "Ja oder Nein erwartet."),
    ("Please choose.", "Bitte auswählen."),
    ("Unknown choice.", "Unbekannte Auswahl."),
    (
        "Between {min} and {max} characters.",
        "Zwischen {min} und {max} Zeichen.",
    ),
    ("Text expected.", "Text erwartet."),
    ("Required field.", "Pflichtfeld."),
    ("At most {max} characters.", "Höchstens {max} Zeichen."),
    (
        "Contains control characters that are not allowed.",
        "Enthält unzulässige Steuerzeichen.",
    ),
    (
        "Full address with http:// or https:// expected.",
        "Vollständige Adresse mit http:// oder https:// erwartet.",
    ),
    (
        "Full address expected, for example https://example.org.",
        "Vollständige Adresse erwartet, zum Beispiel https://example.org.",
    ),
    (
        "Not a valid email address.",
        "Keine gültige E-Mail-Adresse.",
    ),
    ("List expected.", "Liste erwartet."),
    ("At most {max} entries.", "Höchstens {max} Einträge."),
    (
        "Whole number between {min} and {max} expected.",
        "Ganze Zahl zwischen {min} und {max} erwartet.",
    ),
    // Files.
    ("file", "datei"),
    ("File is missing.", "Datei fehlt."),
    (
        "The file could not be read.",
        "Die Datei konnte nicht gelesen werden.",
    ),
    (
        "The file is larger than {size} kB.",
        "Die Datei ist größer als {size} kB.",
    ),
    (
        "Not a certificate in DER or PEM format.",
        "Kein Zertifikat im DER- oder PEM-Format.",
    ),
    ("Not a PKCS#12 file.", "Keine PKCS#12-Datei."),
    ("Not a PNG image.", "Kein PNG-Bild."),
    (
        "Not a font in TrueType or OpenType format.",
        "Keine Schrift im Format TrueType oder OpenType.",
    ),
    // Raw payloads.
    (
        "Please paste the payload again.",
        "Bitte den Inhalt neu einfügen.",
    ),
    (
        "Not valid plist XML: {error}",
        "Kein gültiges Plist-XML: {error}",
    ),
    (
        "Expected a single <dict> with the keys of the payload.",
        "Erwartet wird ein einzelnes <dict> mit den Schlüsseln des Payloads.",
    ),
    (
        "This is a whole profile. Use “Import” in the profile list for that.",
        "Das ist ein ganzes Profil. Dafür gibt es „Importieren“ in der Profilliste.",
    ),
    (
        "The PayloadType key is missing.",
        "Der Schlüssel PayloadType fehlt.",
    ),
];
