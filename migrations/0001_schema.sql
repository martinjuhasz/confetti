-- conf:etti schema. Times are Unix seconds (UTC).

-- Admins, created on their first sign-in through the OpenID Connect provider.
CREATE TABLE users (
    id            INTEGER PRIMARY KEY,
    subject       TEXT NOT NULL UNIQUE,      -- "sub" claim of the provider
    name          TEXT NOT NULL,
    email         TEXT,
    created_at    INTEGER NOT NULL,
    last_login_at INTEGER NOT NULL
);

-- Browser sessions. Only the hash of the cookie value is stored.
CREATE TABLE sessions (
    token_hash TEXT PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE INDEX sessions_expires_at ON sessions (expires_at);

-- Sign-ins in progress, between the redirect to the provider and the callback.
CREATE TABLE login_attempts (
    state_hash    TEXT PRIMARY KEY,
    nonce         TEXT NOT NULL,
    pkce_verifier TEXT NOT NULL,
    return_to     TEXT NOT NULL,
    expires_at    INTEGER NOT NULL
);

-- API tokens for scripts and agents. Only the hash is stored; a token acts as the user who created it.
CREATE TABLE api_tokens (
    id           INTEGER PRIMARY KEY,
    user_id      INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    token_hash   TEXT NOT NULL UNIQUE,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER
);

-- Small values of the instance, such as the check value of the master key.
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value BLOB NOT NULL
);

CREATE TABLE profiles (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL,
    description  TEXT NOT NULL DEFAULT '',
    organization TEXT NOT NULL DEFAULT '',
    identifier   TEXT NOT NULL UNIQUE,       -- PayloadIdentifier
    uuid         TEXT NOT NULL UNIQUE,       -- PayloadUUID
    -- 1 while the draft differs from the latest published version.
    draft_dirty  INTEGER NOT NULL DEFAULT 1,
    archived_at  INTEGER,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    removal_date TEXT,                       -- YYYY-MM-DD
    consent_text TEXT NOT NULL DEFAULT '',
    -- Placeholders as a JSON array.
    variables    TEXT NOT NULL DEFAULT '[]'
);

-- The payloads of the draft.
CREATE TABLE payloads (
    id         INTEGER PRIMARY KEY,
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    kind       TEXT NOT NULL,
    uuid       TEXT NOT NULL UNIQUE,
    position   INTEGER NOT NULL,
    fields     TEXT NOT NULL                 -- JSON object, without secrets
);
CREATE INDEX payloads_profile ON payloads (profile_id, position);

CREATE TABLE payload_secrets (
    payload_id INTEGER NOT NULL REFERENCES payloads (id) ON DELETE CASCADE,
    field      TEXT NOT NULL,
    sealed     BLOB NOT NULL,
    PRIMARY KEY (payload_id, field)
);

CREATE TABLE profile_versions (
    id           INTEGER PRIMARY KEY,
    profile_id   INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    number       INTEGER NOT NULL,
    note         TEXT NOT NULL DEFAULT '',
    published_at INTEGER NOT NULL,
    published_by INTEGER REFERENCES users (id) ON DELETE SET NULL,
    -- The version without secrets (JSON), for preview and comparison.
    snapshot     TEXT NOT NULL,
    -- The finished .mobileconfig including passwords, encrypted.
    sealed       BLOB NOT NULL,
    UNIQUE (profile_id, number)
);

-- One profile in several forms: a set of placeholder values per variant.
CREATE TABLE variants (
    id         INTEGER PRIMARY KEY,
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    -- Values that are not secret, as a JSON object {key: value}.
    vals       TEXT NOT NULL DEFAULT '{}',
    UNIQUE (profile_id, name)
);

CREATE TABLE variant_secrets (
    variant_id INTEGER NOT NULL REFERENCES variants (id) ON DELETE CASCADE,
    key        TEXT NOT NULL,
    sealed     BLOB NOT NULL,
    PRIMARY KEY (variant_id, key)
);

CREATE TABLE download_links (
    id           INTEGER PRIMARY KEY,
    profile_id   INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    variant_id   INTEGER REFERENCES variants (id) ON DELETE CASCADE,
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
