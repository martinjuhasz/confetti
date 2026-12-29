-- Phase 4: Varianten je Person.
-- Ein Profil kann Platzhalter ({{name}}) enthalten. `variables` beschreibt sie als JSON-Liste
-- [{key, label, secret}]; je Person (variants) gibt es einen Satz Werte.
ALTER TABLE profiles ADD COLUMN variables TEXT NOT NULL DEFAULT '[]';

CREATE TABLE variants (
    id         INTEGER PRIMARY KEY,
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    -- Nicht geheime Werte als JSON-Objekt {key: wert}.
    vals       TEXT NOT NULL DEFAULT '{}',
    UNIQUE (profile_id, name)
);

CREATE TABLE variant_secrets (
    variant_id INTEGER NOT NULL REFERENCES variants (id) ON DELETE CASCADE,
    key        TEXT NOT NULL,
    sealed     BLOB NOT NULL,
    PRIMARY KEY (variant_id, key)
);

-- Ein Link oder eine Freigabe liefert die Werte genau einer Person aus.
-- Mit der Person verschwindet ihr Link; eine Freigabe bleibt und verliert nur die Zuordnung.
ALTER TABLE download_links ADD COLUMN variant_id INTEGER REFERENCES variants (id) ON DELETE CASCADE;
ALTER TABLE profile_grants ADD COLUMN variant_id INTEGER REFERENCES variants (id) ON DELETE SET NULL;
