//! German texts of delivery (links and the install page), variants, the version comparison and the import.

pub(super) const DE: &[(&str, &str)] = &[
    // delivery.rs: links
    (
        "Please state who or which device the link is for (at most 100 characters).",
        "Bitte angeben, für wen oder welches Gerät der Link ist (höchstens 100 Zeichen).",
    ),
    ("Unknown lifetime.", "Unbekannte Laufzeit."),
    (
        "The profile has no published version yet.",
        "Das Profil hat noch keine veröffentlichte Version.",
    ),
    (
        "Please choose the variant the link delivers.",
        "Bitte die Variante wählen, die der Link ausliefert.",
    ),
    (
        "Link “{label}” created, valid until {date}",
        "Link „{label}“ angelegt, gültig bis {date}",
    ),
    (
        "Link “{label}” created, valid until {date}, single use",
        "Link „{label}“ angelegt, gültig bis {date}, einmalig",
    ),
    ("Link “{label}” revoked", "Link „{label}“ widerrufen"),
    (
        "Version {number} downloaded via link “{label}”",
        "Version {number} über Link „{label}“ geladen",
    ),
    ("Device (link)", "Gerät (Link)"),
    // delivery.rs: the page for a link that does not work
    ("Link not available", "Link nicht verfügbar"),
    ("This link does not work", "Dieser Link funktioniert nicht"),
    (
        "Please ask for a new link.",
        "Bitte lass dir einen neuen Link geben.",
    ),
    (
        "The address is unknown or incomplete.",
        "Die Adresse ist unbekannt oder unvollständig.",
    ),
    ("It has been revoked.", "Er wurde zurückgezogen."),
    (
        "It was meant for a single download and has already been used.",
        "Er war nur für einen einzigen Abruf gedacht und wurde schon benutzt.",
    ),
    ("It has expired.", "Er ist abgelaufen."),
    (
        "The profile is not completely set up for this link yet.",
        "Das Profil ist für diesen Link noch nicht vollständig eingerichtet.",
    ),
    (
        "The profile is no longer offered.",
        "Das Profil wird nicht mehr angeboten.",
    ),
    (
        "It has just been used or has expired.",
        "Er wurde gerade eben schon benutzt oder ist abgelaufen.",
    ),
    // delivery.rs: the install page
    ("Version {number} of {date}", "Version {number} vom {date}"),
    (
        "This profile sets up accounts and settings on your iPhone or iPad.",
        "Dieses Profil richtet Konten und Einstellungen auf deinem iPhone oder iPad ein.",
    ),
    ("Download profile", "Profil laden"),
    (
        "Open this page in <strong>Safari</strong>. Other browsers cannot install profiles.",
        "Öffne diese Seite in <strong>Safari</strong>. Andere Browser können Profile nicht installieren.",
    ),
    (
        "Tap “Download profile” and then “Allow”.",
        "Tippe auf „Profil laden“ und dann auf „Zulassen“.",
    ),
    (
        "Open <strong>Settings</strong>. “Profile Downloaded” appears at the very top. If not: General, then “VPN &amp; Device Management”.",
        "Öffne die <strong>Einstellungen</strong>. Ganz oben steht „Profil geladen“. Falls nicht: Allgemein, dann „VPN und Geräteverwaltung“.",
    ),
    (
        "Tap “Install”, enter your device passcode and confirm.",
        "Tippe auf „Installieren“, gib deinen Gerätecode ein und bestätige.",
    ),
    ("Good to know", "Gut zu wissen"),
    (
        "Is an older version already installed?",
        "Schon eine ältere Version installiert?",
    ),
    (
        "Remove it first: Settings, General, “VPN &amp; Device Management”, choose the profile, “Remove Profile”. Otherwise the device may ask for the passwords of the accounts.",
        "Lösche sie zuerst: Einstellungen, Allgemein, „VPN und Geräteverwaltung“, Profil auswählen, „Profil entfernen“. Sonst fragt das Gerät womöglich nach den Passwörtern der Accounts.",
    ),
    (
        "Its Wi-Fi and VPN are gone until the new version is installed, so make sure that you can open this page without them.",
        "WLAN und VPN daraus fehlen, bis die neue Version installiert ist. Achte also darauf, dass du diese Seite auch ohne sie öffnen kannst.",
    ),
    (
        "iOS shows the profile as “Not Signed”; that is expected here.",
        "iOS zeigt das Profil als „Nicht signiert“ an; das ist hier zu erwarten.",
    ),
    (
        "If “Stolen Device Protection” is turned on, iOS requires a one-hour wait outside familiar locations.",
        "Ist „Schutz für gestohlene Geräte“ eingeschaltet, verlangt iOS außerhalb vertrauter Orte eine Stunde Wartezeit.",
    ),
    (
        "To update later, simply download the profile again; it replaces the old one.",
        "Um später zu aktualisieren, lädst du das Profil einfach erneut; es ersetzt das alte.",
    ),
    (
        "The link is valid for about {n} more minutes.",
        "Der Link gilt noch etwa {n} Minuten.",
    ),
    (
        "The link is valid for about {n} more hours.",
        "Der Link gilt noch etwa {n} Stunden.",
    ),
    (
        "The link is valid for about {n} more days.",
        "Der Link gilt noch etwa {n} Tage.",
    ),
    (
        "It can be used only once.",
        "Er lässt sich nur ein einziges Mal benutzen.",
    ),
    // diff.rs
    ("General", "Allgemein"),
    ("Description", "Beschreibung"),
    ("Organization", "Organisation"),
    ("Notice before installation", "Hinweis vor der Installation"),
    ("Remove automatically on", "Von selbst entfernen am"),
    ("Yes", "Ja"),
    ("No", "Nein"),
    ("stored", "gespeichert"),
    ("changed", "geändert"),
    ("(missing)", "(fehlt)"),
    ("{name} (new content)", "{name} (neuer Inhalt)"),
    ("File", "Datei"),
    // variants.rs
    (
        "“{name}” still lacks the value for “{label}”.",
        "Für „{name}“ fehlt noch der Wert für „{label}“.",
    ),
    ("At most 20 placeholders.", "Höchstens 20 Platzhalter."),
    (
        "Only lowercase letters, digits and underscores, at most 30 characters.",
        "Nur Kleinbuchstaben, Ziffern und Unterstrich, höchstens 30 Zeichen.",
    ),
    ("Already exists.", "Gibt es schon."),
    ("Between 1 and 60 characters.", "Zwischen 1 und 60 Zeichen."),
    ("Text expected.", "Text erwartet."),
    ("At most 2000 characters.", "Höchstens 2000 Zeichen."),
    (
        "Contains control characters, which are not allowed.",
        "Enthält unzulässige Steuerzeichen.",
    ),
    (
        "This profile already has a variant with this name.",
        "Diese Variante gibt es in diesem Profil schon.",
    ),
    ("Placeholders removed", "Platzhalter entfernt"),
    (
        "Placeholders set: {names}",
        "Platzhalter festgelegt: {names}",
    ),
    ("Variant created: {name}", "Variante angelegt: {name}"),
    (
        "Values of the variant changed: {name}",
        "Werte der Variante geändert: {name}",
    ),
    (
        "Values of the variant changed: {name} (secret value set anew)",
        "Werte der Variante geändert: {name} (geheimer Wert neu gesetzt)",
    ),
    ("Variant removed: {name}", "Variante entfernt: {name}"),
    // import.rs
    (
        "The file does not contain a profile in XML format.",
        "Die Datei enthält kein Profil im XML-Format.",
    ),
    (
        "The file is not a valid profile: {error}",
        "Die Datei ist kein gültiges Profil: {error}",
    ),
    (
        "The file is not a valid profile.",
        "Die Datei ist kein gültiges Profil.",
    ),
    (
        "Encrypted profiles cannot be imported.",
        "Verschlüsselte Profile lassen sich nicht importieren.",
    ),
    (
        "The file is not a configuration profile (PayloadType is not “Configuration”).",
        "Die Datei ist kein Konfigurationsprofil (PayloadType ist nicht „Configuration“).",
    ),
    ("File is missing.", "Datei fehlt."),
    (
        "The profile contains no payloads.",
        "Das Profil enthält keine Inhalte.",
    ),
    (
        "The profile contains more than 100 payloads.",
        "Das Profil enthält mehr als 100 Inhalte.",
    ),
    ("Imported profile", "Importiertes Profil"),
    (
        "Imported from file: {count} payloads, {raw} of them unchanged as XML",
        "Aus Datei importiert: {count} Inhalte, davon {raw} unverändert als XML",
    ),
];
