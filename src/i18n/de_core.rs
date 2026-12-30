//! German texts of the shared parts: errors, sign-in, audit.

pub(super) const DE: &[(&str, &str)] = &[
    ("Internal error.", "Interner Fehler."),
    ("Not signed in.", "Nicht angemeldet."),
    ("Not allowed.", "Keine Berechtigung."),
    ("Not found.", "Nicht gefunden."),
    ("API token “{name}”", "API-Token „{name}“"),
    (
        "Please say what the token is for (at most 60 characters).",
        "Bitte angeben, wofür das Token ist (höchstens 60 Zeichen).",
    ),
    (
        "There are already 50 tokens. Revoke one first.",
        "Es gibt schon 50 Tokens. Bitte erst eines widerrufen.",
    ),
    ("API token “{name}” created", "API-Token „{name}“ angelegt"),
    (
        "API token “{name}” revoked",
        "API-Token „{name}“ widerrufen",
    ),
    (
        "Please check the marked fields.",
        "Bitte die markierten Felder prüfen.",
    ),
    (
        "Interface not built (frontend/build is missing)",
        "Oberfläche nicht gebaut (frontend/build fehlt)",
    ),
];
