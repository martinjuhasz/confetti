-- Schlüssel-Wert-Ablage für den Dienst selbst (zum Beispiel der Prüfwert des Hauptschlüssels).
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value BLOB NOT NULL
);

-- Ein Profil samt seinem Entwurf. Bezeichner und UUID bleiben über alle Versionen gleich,
-- damit eine neue Version auf dem Gerät die alte ersetzt.
CREATE TABLE profiles (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL,
    description  TEXT NOT NULL DEFAULT '',
    organization TEXT NOT NULL DEFAULT '',
    identifier   TEXT NOT NULL UNIQUE,       -- PayloadIdentifier
    uuid         TEXT NOT NULL UNIQUE,       -- PayloadUUID
    -- 1, solange der Entwurf vom zuletzt veröffentlichten Stand abweicht.
    draft_dirty  INTEGER NOT NULL DEFAULT 1,
    archived_at  INTEGER,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
);

-- Payloads des Entwurfs. Geheime Felder stehen nicht in "fields".
CREATE TABLE payloads (
    id         INTEGER PRIMARY KEY,
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    kind       TEXT NOT NULL,
    uuid       TEXT NOT NULL UNIQUE,
    position   INTEGER NOT NULL,
    fields     TEXT NOT NULL                 -- JSON-Objekt
);
CREATE INDEX payloads_profile ON payloads (profile_id, position);

-- Geheime Felder, verschlüsselt mit dem Hauptschlüssel (Nonce + Chiffrat in "sealed").
CREATE TABLE payload_secrets (
    payload_id INTEGER NOT NULL REFERENCES payloads (id) ON DELETE CASCADE,
    field      TEXT NOT NULL,
    sealed     BLOB NOT NULL,
    PRIMARY KEY (payload_id, field)
);

-- Veröffentlichte, unveränderliche Stände.
CREATE TABLE profile_versions (
    id           INTEGER PRIMARY KEY,
    profile_id   INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    number       INTEGER NOT NULL,
    note         TEXT NOT NULL DEFAULT '',
    published_at INTEGER NOT NULL,
    published_by INTEGER REFERENCES users (id) ON DELETE SET NULL,
    -- Stand ohne Geheimnisse (JSON), für Vorschau und Vergleich.
    snapshot     TEXT NOT NULL,
    -- Die fertige .mobileconfig samt Passwörtern, verschlüsselt.
    sealed       BLOB NOT NULL,
    UNIQUE (profile_id, number)
);
