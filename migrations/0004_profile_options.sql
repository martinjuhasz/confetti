-- Phase 3: Angaben auf Profilebene.
-- removal_date: Tag (JJJJ-MM-TT), an dem das Gerät das Profil von selbst entfernt; NULL = nie.
-- consent_text: Text, den das Gerät vor der Installation anzeigt.
ALTER TABLE profiles ADD COLUMN removal_date TEXT;
ALTER TABLE profiles ADD COLUMN consent_text TEXT NOT NULL DEFAULT '';
