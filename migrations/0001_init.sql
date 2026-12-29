-- Zeitpunkte sind Unix-Sekunden (UTC).

CREATE TABLE users (
    id            INTEGER PRIMARY KEY,
    subject       TEXT NOT NULL UNIQUE,      -- "sub" des OIDC-Anbieters
    name          TEXT NOT NULL,
    email         TEXT,
    role          TEXT NOT NULL CHECK (role IN ('admin', 'reader')),
    created_at    INTEGER NOT NULL,
    last_login_at INTEGER NOT NULL
);

-- Sitzungen: im Cookie steht ein Zufallstoken, hier nur dessen SHA-256.
CREATE TABLE sessions (
    token_hash TEXT PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE INDEX sessions_expires_at ON sessions (expires_at);

-- Laufende Anmeldungen zwischen Weiterleitung zum Anbieter und Rückkehr.
CREATE TABLE login_attempts (
    state_hash    TEXT PRIMARY KEY,
    nonce         TEXT NOT NULL,
    pkce_verifier TEXT NOT NULL,
    return_to     TEXT NOT NULL,
    expires_at    INTEGER NOT NULL
);
