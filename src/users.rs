//! Nutzer und Rollen.

use serde::Serialize;
use sqlx::SqlitePool;

use crate::db::now;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Darf alles anlegen, ändern und ausliefern.
    Admin,
    /// Darf freigegebene Profile sehen und herunterladen, aber nichts ändern.
    Reader,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Reader => "reader",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "admin" => Some(Self::Admin),
            "reader" => Some(Self::Reader),
            _ => None,
        }
    }

    /// Admin ist, wer in der Admin-Gruppe des OIDC-Anbieters ist. Alle anderen sind Leser.
    pub fn from_groups<S: AsRef<str>>(groups: &[S], admin_group: &str) -> Self {
        if groups.iter().any(|g| g.as_ref() == admin_group) {
            Self::Admin
        } else {
            Self::Reader
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
    pub role: Role,
    pub last_login_at: i64,
    /// Nur für Leser von Belang: sieht alle Profile statt nur einzeln freigegebener.
    pub all_profiles: bool,
}

type UserRow = (i64, String, Option<String>, String, i64, bool);

fn from_row((id, name, email, role, last_login_at, all_profiles): UserRow) -> User {
    // Die Spalte hat eine CHECK-Bedingung; ein unbekannter Wert bekommt die schwächere Rolle.
    let role = Role::parse(&role).unwrap_or(Role::Reader);
    User {
        id,
        name,
        email,
        role,
        last_login_at,
        all_profiles,
    }
}

const COLUMNS: &str = "id, name, email, role, last_login_at, all_profiles";

/// Legt den Nutzer bei der ersten Anmeldung an und frischt sonst Name, E-Mail und Rolle auf.
pub async fn upsert_on_login(
    pool: &SqlitePool,
    subject: &str,
    name: &str,
    email: Option<&str>,
    role: Role,
) -> sqlx::Result<User> {
    let t = now();
    let row: UserRow = sqlx::query_as(&format!(
        "INSERT INTO users (subject, name, email, role, created_at, last_login_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (subject) DO UPDATE SET
             name = excluded.name, email = excluded.email, role = excluded.role,
             last_login_at = excluded.last_login_at
         RETURNING {COLUMNS}"
    ))
    .bind(subject)
    .bind(name)
    .bind(email)
    .bind(role.as_str())
    .bind(t)
    .bind(t)
    .fetch_one(pool)
    .await?;
    Ok(from_row(row))
}

pub async fn list(pool: &SqlitePool) -> sqlx::Result<Vec<User>> {
    let rows: Vec<UserRow> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM users ORDER BY name COLLATE NOCASE, id"
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(from_row).collect())
}

pub async fn by_session(pool: &SqlitePool, token_hash: &str) -> sqlx::Result<Option<User>> {
    let row: Option<UserRow> = sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.role, u.last_login_at, u.all_profiles
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ? AND s.expires_at > ?",
    )
    .bind(token_hash)
    .bind(now())
    .fetch_optional(pool)
    .await?;
    Ok(row.map(from_row))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolle_aus_gruppen() {
        assert_eq!(
            Role::from_groups(&["familie", "mopo-admins"], "mopo-admins"),
            Role::Admin
        );
        assert_eq!(Role::from_groups(&["familie"], "mopo-admins"), Role::Reader);
        assert_eq!(Role::from_groups::<&str>(&[], "mopo-admins"), Role::Reader);
        // Kein Teiltreffer und keine Großschreibung als Treffer.
        assert_eq!(
            Role::from_groups(&["mopo-admins-test", "Mopo-Admins"], "mopo-admins"),
            Role::Reader
        );
    }
}
