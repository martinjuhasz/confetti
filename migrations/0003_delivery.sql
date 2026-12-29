-- Leser sehen entweder alle Profile oder nur einzeln freigegebene.
ALTER TABLE users ADD COLUMN all_profiles INTEGER NOT NULL DEFAULT 0;

CREATE TABLE profile_grants (
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    PRIMARY KEY (profile_id, user_id)
);

-- Download-Links: Die Adresse enthält ein Zufallstoken, hier steht nur dessen SHA-256.
-- Ein Link liefert immer die neueste veröffentlichte Version seines Profils.
CREATE TABLE download_links (
    id           INTEGER PRIMARY KEY,
    profile_id   INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    token_hash   TEXT NOT NULL UNIQUE,
    label        TEXT NOT NULL,
    single_use   INTEGER NOT NULL DEFAULT 0,
    created_by   INTEGER REFERENCES users (id) ON DELETE SET NULL,
    created_at   INTEGER NOT NULL,
    expires_at   INTEGER NOT NULL,
    revoked_at   INTEGER,
    use_count    INTEGER NOT NULL DEFAULT 0,
    last_used_at INTEGER,
    last_version INTEGER
);
CREATE INDEX download_links_profile ON download_links (profile_id);

-- Protokoll: wer hat wann was getan. Enthält nie Passwörter oder Link-Token.
CREATE TABLE audit_log (
    id           INTEGER PRIMARY KEY,
    at           INTEGER NOT NULL,
    actor        TEXT NOT NULL,
    profile_id   INTEGER REFERENCES profiles (id) ON DELETE SET NULL,
    profile_name TEXT,
    text         TEXT NOT NULL
);
CREATE INDEX audit_log_profile ON audit_log (profile_id, id);
