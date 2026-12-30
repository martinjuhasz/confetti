//! Users. Every user is an admin; whoever is not in the admin group does not get in at all.

use serde::Serialize;
use sqlx::SqlitePool;

use crate::db::now;

/// Access is granted to members of the admin group at the OIDC provider. Everyone else is turned away.
pub fn is_admin<S: AsRef<str>>(groups: &[S], admin_group: &str) -> bool {
    groups.iter().any(|g| g.as_ref() == admin_group)
}

#[derive(Clone, Debug, Serialize)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
    pub last_login_at: i64,
}

type UserRow = (i64, String, Option<String>, i64);

fn from_row((id, name, email, last_login_at): UserRow) -> User {
    User {
        id,
        name,
        email,
        last_login_at,
    }
}

const COLUMNS: &str = "id, name, email, last_login_at";

/// Creates the user on the first sign-in and otherwise refreshes name and email.
pub async fn upsert_on_login(
    pool: &SqlitePool,
    subject: &str,
    name: &str,
    email: Option<&str>,
) -> sqlx::Result<User> {
    let t = now();
    let row: UserRow = sqlx::query_as(&format!(
        "INSERT INTO users (subject, name, email, created_at, last_login_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (subject) DO UPDATE SET
             name = excluded.name, email = excluded.email,
             last_login_at = excluded.last_login_at
         RETURNING {COLUMNS}"
    ))
    .bind(subject)
    .bind(name)
    .bind(email)
    .bind(t)
    .bind(t)
    .fetch_one(pool)
    .await?;
    Ok(from_row(row))
}

pub async fn by_session(pool: &SqlitePool, token_hash: &str) -> sqlx::Result<Option<User>> {
    let row: Option<UserRow> = sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.last_login_at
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
    fn access_from_groups() {
        assert!(is_admin(&["family", "confetti-admins"], "confetti-admins"));
        assert!(!is_admin(&["family"], "confetti-admins"));
        assert!(!is_admin::<&str>(&[], "confetti-admins"));
        // Neither a partial match nor a different case counts.
        assert!(!is_admin(
            &["confetti-admins-test", "Confetti-Admins"],
            "confetti-admins"
        ));
    }
}
