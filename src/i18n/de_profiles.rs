//! German texts of profiles, their versions and the generated profile (`profiles.rs`, `render.rs`).

pub(super) const DE: &[(&str, &str)] = &[
    // Inside the generated profile.
    ("Version {number} of {date}", "Version {number} vom {date}"),
    (
        "Draft, not yet published",
        "Entwurf, noch nicht veröffentlicht",
    ),
    (
        "Is an older version of this profile installed? Remove it first, otherwise the device may ask for passwords.",
        "Ist eine ältere Version dieses Profils installiert? Lösche sie zuerst, sonst fragt das Gerät womöglich nach Passwörtern.",
    ),
    ("(Content)", "(Inhalt)"),
    (
        "(XML, stored encrypted)",
        "(XML, verschlüsselt gespeichert)",
    ),
    (
        "(File {name}, stored encrypted)",
        "(Datei {name}, verschlüsselt gespeichert)",
    ),
    (
        "(File {name}, {size} bytes)",
        "(Datei {name}, {size} Bytes)",
    ),
    ("file", "datei"),
    // Validation of the general settings.
    ("Required field.", "Pflichtfeld."),
    ("At most {max} characters.", "Höchstens {max} Zeichen."),
    (
        "Expected a date in the format YYYY-MM-DD.",
        "Datum im Format JJJJ-MM-TT erwartet.",
    ),
    (
        "The date must be in the future.",
        "Das Datum muss in der Zukunft liegen.",
    ),
    // Conflicts and bad requests.
    (
        "The profile has already been published. It can be archived, but not deleted.",
        "Das Profil wurde schon veröffentlicht. Es lässt sich archivieren, aber nicht löschen.",
    ),
    ("Unknown kind.", "Unbekannte Art."),
    (
        "The profile has no payloads yet.",
        "Das Profil hat noch keine Inhalte.",
    ),
    (
        "Nothing has changed since version {latest}.",
        "Seit Version {latest} hat sich nichts geändert.",
    ),
    (
        "The removal date is in the past. Please change it under “General”.",
        "Das Datum zum Entfernen liegt in der Vergangenheit. Bitte unter „Allgemein“ ändern.",
    ),
    (
        "“{title}” is incomplete. Please open and save it.",
        "„{title}“ ist unvollständig. Bitte öffnen und speichern.",
    ),
    (
        "The placeholder {placeholder} is not defined. Please define it under “Variants” or remove it from the payload.",
        "Der Platzhalter {placeholder} ist nicht festgelegt. Bitte unter „Varianten“ festlegen oder aus dem Inhalt entfernen.",
    ),
    (
        "This profile only exists as a variant. Please choose a variant.",
        "Dieses Profil gibt es nur als Variante. Bitte eine Variante wählen.",
    ),
    // Audit entries.
    ("Profile created", "Profil angelegt"),
    ("General settings changed", "Allgemeine Angaben geändert"),
    ("Profile archived", "Profil archiviert"),
    ("Profile restored", "Profil wiederhergestellt"),
    ("Profile “{name}” deleted", "Profil „{name}“ gelöscht"),
    (
        "Created as a copy of “{name}”",
        "Als Kopie von „{name}“ angelegt",
    ),
    ("Payload added: {title}", "Inhalt hinzugefügt: {title}"),
    ("Payload changed: {title}", "Inhalt geändert: {title}"),
    (
        "Payload changed: {title} (password or secret file set anew)",
        "Inhalt geändert: {title} (Passwort oder geheime Datei neu gesetzt)",
    ),
    (
        "Payload changed: {title} (password removed)",
        "Inhalt geändert: {title} (Passwort entfernt)",
    ),
    ("Payload removed: {title}", "Inhalt entfernt: {title}"),
    (
        "Version {number} published",
        "Version {number} veröffentlicht",
    ),
    (
        "Version {number} published: {note}",
        "Version {number} veröffentlicht: {note}",
    ),
    (
        "Version {number} downloaded as variant “{variant}”",
        "Version {number} als Variante „{variant}“ geladen",
    ),
    (
        "Version {number} downloaded as a file",
        "Version {number} als Datei geladen",
    ),
    // Names.
    ("Copy of {name}", "Kopie von {name}"),
    ("profile", "profil"),
];
