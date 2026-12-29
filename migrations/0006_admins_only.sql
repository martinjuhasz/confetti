-- Mopo ist ein reines Admin-Werkzeug: Anmelden darf sich nur, wer in der Admin-Gruppe ist.
-- Leser, ihre Freigaben und die Rolle fallen weg; aufs Gerät kommt ein Profil nur noch per Link.
DROP TABLE profile_grants;

-- Ohne Rolle wäre eine laufende Sitzung eines Lesers eine Admin-Sitzung. Deshalb gehen die Leser samt Sitzungen.
DELETE FROM sessions WHERE user_id IN (SELECT id FROM users WHERE role != 'admin');
DELETE FROM users WHERE role != 'admin';

ALTER TABLE users DROP COLUMN all_profiles;
ALTER TABLE users DROP COLUMN role;
