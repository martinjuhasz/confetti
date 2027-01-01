//! Path A, manual delivery: download links with an install page.
//!
//! A link always delivers the latest published version. Whoever has the link gets the passwords in
//! plain text; that is why links expire, can be revoked and are stored only as a hash.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    AppState, audit,
    db::now,
    error::ApiError,
    i18n::{self, t, tf},
    payloads::FieldError,
    profiles::{self, VersionFile},
    render,
    session::{self, CurrentUser},
    variants,
};

pub fn api_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_links, create_link))
        .routes(routes!(revoke_link))
}

/// Pages for devices, without sign-in.
pub fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/p/{token}", get(landing))
        .route("/p/{token}/profile.mobileconfig", get(link_download))
}

async fn profile_name(state: &AppState, id: i64) -> Result<String, ApiError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT name FROM profiles WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    Ok(row.ok_or(ApiError::NotFound)?.0)
}

// ---------------------------------------------------------------- Links

/// Lifetimes on offer, in hours. Short by default because the link gives away the passwords.
const LIFETIMES: [i64; 4] = [1, 24, 24 * 7, 24 * 30];

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Link {
    pub id: i64,
    pub label: String,
    pub single_use: bool,
    pub created_at: i64,
    pub expires_at: i64,
    pub use_count: i64,
    pub last_used_at: Option<i64>,
    pub last_version: Option<i64>,
    /// Name of the variant whose values the link delivers.
    pub variant: Option<String>,
    /// `active`, `expired`, `revoked` or `used`.
    pub status: &'static str,
}

type LinkRow = (
    i64,
    String,
    bool,
    i64,
    i64,
    Option<i64>,
    i64,
    Option<i64>,
    Option<i64>,
    Option<String>,
);

// Goes into SQL through AssertSqlSafe: a constant, never input.
const LINK_COLUMNS: &str = "id, label, single_use, created_at, expires_at, revoked_at, use_count, last_used_at, last_version,
     (SELECT name FROM variants v WHERE v.id = download_links.variant_id)";

fn link_status(
    single_use: bool,
    expires_at: i64,
    revoked_at: Option<i64>,
    use_count: i64,
) -> &'static str {
    if revoked_at.is_some() {
        "revoked"
    } else if single_use && use_count > 0 {
        "used"
    } else if expires_at <= now() {
        "expired"
    } else {
        "active"
    }
}

fn link(row: LinkRow) -> Link {
    let (
        id,
        label,
        single_use,
        created_at,
        expires_at,
        revoked_at,
        use_count,
        last_used_at,
        last_version,
        variant,
    ) = row;
    Link {
        id,
        label,
        single_use,
        created_at,
        expires_at,
        use_count,
        last_used_at,
        last_version,
        variant,
        status: link_status(single_use, expires_at, revoked_at, use_count),
    }
}

/// The links of a profile with their state and use.
///
/// A link always delivers the latest published version; publishing again does not require a new link.
#[utoipa::path(get, path = "/profiles/{id}/links", tag = "Links", params(("id" = i64, Path, description = "Profile")), responses(
    (status = 200, description = "The links, without their URLs", body = [Link])
))]
async fn list_links(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Link>>, ApiError> {
    profile_name(&state, id).await?;
    let rows: Vec<LinkRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LINK_COLUMNS} FROM download_links WHERE profile_id = ? ORDER BY id DESC"
    )))
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows.into_iter().map(link).collect()))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct LinkInput {
    #[serde(default)]
    label: String,
    hours: i64,
    #[serde(default)]
    single_use: bool,
    /// Variant whose values the link delivers; required when the profile has placeholders.
    #[serde(default)]
    variant_id: Option<i64>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct CreatedLink {
    link: Link,
    /// The install page for the device. It appears only here: keep it, or create a new link.
    url: String,
    /// The same address as a QR code.
    qr_svg: String,
}

/// Creates a link. Its address and QR code appear only in this response; only the hash is stored.
///
/// A profile with placeholders needs `variant_id`.
#[utoipa::path(post, path = "/profiles/{id}/links", tag = "Links", params(("id" = i64, Path, description = "Profile")), request_body = LinkInput, responses(
    (status = 201, description = "The link with its URL and QR code", body = CreatedLink),
    (status = 409, description = "Nothing has been published yet, or the variant is missing or lacks a value", body = crate::error::ErrorBody)
))]
async fn create_link(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<LinkInput>,
) -> Result<(StatusCode, Json<CreatedLink>), ApiError> {
    let name = profile_name(&state, id).await?;
    let label = input.label.trim().to_owned();
    let mut errors = Vec::new();
    if label.is_empty() || label.chars().count() > 100 {
        errors.push(FieldError {
            field: "label".into(),
            message: t(
                "Please state who or which device the link is for (at most 100 characters).",
            )
            .into(),
        });
    }
    if !LIFETIMES.contains(&input.hours) {
        errors.push(FieldError {
            field: "hours".into(),
            message: t("Unknown lifetime.").into(),
        });
    }
    if !errors.is_empty() {
        return Err(ApiError::Invalid(errors));
    }
    let published: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM profile_versions WHERE profile_id = ? LIMIT 1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    if published.is_none() {
        return Err(ApiError::Conflict(
            t("The profile has no published version yet.").to_owned(),
        ));
    }
    let has_variables = {
        let mut conn = state.db.acquire().await?;
        !variants::variables(&mut conn, id).await?.is_empty()
    };
    let variant_id = match (has_variables, input.variant_id) {
        (false, _) => None,
        (true, None) => {
            return Err(ApiError::Invalid(vec![FieldError {
                field: "variant_id".into(),
                message: t("Please choose the variant the link delivers.").into(),
            }]));
        }
        (true, Some(variant)) => {
            // Also checks that the variant belongs to this profile and has all its values.
            variants::values(&state, id, variant).await?;
            Some(variant)
        }
    };

    let token = session::random_token();
    let at = now();
    let (link_id,): (i64,) = sqlx::query_as(
        "INSERT INTO download_links (profile_id, token_hash, label, single_use, created_by, created_at, expires_at, variant_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(id)
    .bind(session::hash_token(&token))
    .bind(&label)
    .bind(input.single_use)
    .bind(user.id)
    .bind(at)
    .bind(at + input.hours * 3600)
    .bind(variant_id)
    .fetch_one(&state.db)
    .await?;
    let row: LinkRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LINK_COLUMNS} FROM download_links WHERE id = ?"
    )))
    .bind(link_id)
    .fetch_one(&state.db)
    .await?;

    let url = format!("{}/p/{token}", state.config.public_origin());
    let qr = qrcode::QrCode::new(url.as_bytes())
        .map_err(|e| anyhow::anyhow!("creating the QR code: {e}"))?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(220, 220)
        .build();
    let until = i18n::date(at + input.hours * 3600);
    let args: [(&str, &(dyn std::fmt::Display + Sync)); 2] = [("label", &label), ("date", &until)];
    let text = if input.single_use {
        tf(
            "Link “{label}” created, valid until {date}, single use",
            &args,
        )
    } else {
        tf("Link “{label}” created, valid until {date}", &args)
    };
    audit::record(&user.name, Some((id, &name)), &text);
    Ok((
        StatusCode::CREATED,
        Json(CreatedLink {
            link: link(row),
            url,
            qr_svg: qr,
        }),
    ))
}

/// Revokes a link. It delivers nothing from then on.
#[utoipa::path(delete, path = "/profiles/{id}/links/{link_id}", tag = "Links", params(("id" = i64, Path, description = "Profile"), ("link_id" = i64, Path, description = "Link")), responses(
    (status = 204, description = "Revoked")
))]
async fn revoke_link(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path((id, link_id)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    let name = profile_name(&state, id).await?;
    let row: Option<(String,)> = sqlx::query_as(
        "UPDATE download_links SET revoked_at = COALESCE(revoked_at, ?) WHERE id = ? AND profile_id = ?
         RETURNING label",
    )
    .bind(now())
    .bind(link_id)
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let (label,) = row.ok_or(ApiError::NotFound)?;
    audit::record(
        &user.name,
        Some((id, &name)),
        &tf("Link “{label}” revoked", &[("label", &label)]),
    );
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------- Pages for the device

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Self-contained HTML page without scripts, so that it looks the same in every browser and link preview.
fn page(status: StatusCode, title: &str, body: &str) -> Response {
    let html = format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>{title}</title>
<style>
:root {{ color-scheme: light dark; font-family: system-ui, -apple-system, sans-serif; line-height: 1.5; }}
body {{ margin: 0 auto; max-width: 34rem; padding: 1.5rem 1.25rem 3rem; }}
h1 {{ font-size: 1.5rem; margin: 0 0 .25rem; }}
.muted {{ color: #6b7280; margin: 0 0 1.25rem; }}
.button {{ display: block; text-align: center; padding: .9rem 1rem; border-radius: 12px; background: #1f5fbf;
  color: #fff; font-weight: 600; text-decoration: none; margin: 1.25rem 0; }}
ol {{ padding-left: 1.25rem; }}
li {{ margin-bottom: .6rem; }}
.note {{ border: 1px solid #9ca3af66; border-radius: 12px; padding: .75rem 1rem; margin-top: 1rem; }}
.note h2 {{ font-size: 1rem; margin: 0 0 .25rem; }}
.note p {{ margin: 0; }}
</style>
</head>
<body>
{body}
</body>
</html>
"#,
        lang = i18n::lang().code(),
        title = escape(title),
    );
    let mut response = (status, html).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'",
        ),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    response
}

fn unavailable(status: StatusCode, reason: &str) -> Response {
    page(
        status,
        t("Link not available"),
        &format!(
            "<h1>{}</h1>\n<p>{}</p>\n<p class=\"muted\">{}</p>",
            t("This link does not work"),
            escape(reason),
            t("Please ask for a new link.")
        ),
    )
}

type OpenLinkRow = (i64, i64, String, bool, i64, Option<i64>, i64, Option<i64>);

struct OpenLink {
    id: i64,
    profile_id: i64,
    label: String,
    single_use: bool,
    expires_at: i64,
    file: VersionFile,
}

/// Looks up the link for the token and its file. On failure, the finished error page.
async fn open_link(state: &AppState, token: &str) -> Result<OpenLink, Response> {
    let internal = |e: ApiError| e.into_response();
    let row: Option<OpenLinkRow> = sqlx::query_as(
        "SELECT id, profile_id, label, single_use, expires_at, revoked_at, use_count, variant_id
         FROM download_links WHERE token_hash = ?",
    )
    .bind(session::hash_token(token))
    .fetch_optional(&state.db)
    .await
    .map_err(|e| internal(e.into()))?;
    let Some((id, profile_id, label, single_use, expires_at, revoked_at, use_count, variant_id)) =
        row
    else {
        return Err(unavailable(
            StatusCode::NOT_FOUND,
            t("The address is unknown or incomplete."),
        ));
    };
    let reason = match link_status(single_use, expires_at, revoked_at, use_count) {
        "revoked" => Some(t("It has been revoked.")),
        "used" => Some(t(
            "It was meant for a single download and has already been used.",
        )),
        "expired" => Some(t("It has expired.")),
        _ => None,
    };
    if let Some(reason) = reason {
        return Err(unavailable(StatusCode::GONE, reason));
    }
    let file = match profiles::version_file(state, profile_id, None, variant_id).await {
        // Placeholders without a variant or without all values: the details are only the admin's business.
        Err(ApiError::Conflict(_)) => {
            return Err(unavailable(
                StatusCode::CONFLICT,
                t("The profile is not completely set up for this link yet."),
            ));
        }
        other => other.map_err(internal)?,
    };
    match file {
        Some(file) if !file.archived => Ok(OpenLink {
            id,
            profile_id,
            label,
            single_use,
            expires_at,
            file,
        }),
        _ => Err(unavailable(
            StatusCode::GONE,
            t("The profile is no longer offered."),
        )),
    }
}

/// The sentence saying how much longer the link is valid.
fn remaining(expires_at: i64) -> String {
    let seconds = (expires_at - now()).max(0);
    match seconds {
        s if s < 2 * 3600 => tf(
            "The link is valid for about {n} more minutes.",
            &[("n", &(s / 60).max(1))],
        ),
        s if s < 48 * 3600 => tf(
            "The link is valid for about {n} more hours.",
            &[("n", &(s / 3600))],
        ),
        s => tf(
            "The link is valid for about {n} more days.",
            &[("n", &(s / 86_400))],
        ),
    }
}

/// The install page behind the link. It does not use up a single-use link,
/// so that a link preview in a messenger does not invalidate it.
async fn landing(State(state): State<AppState>, Path(token): Path<String>) -> Response {
    let link = match open_link(&state, &token).await {
        Ok(link) => link,
        Err(response) => return response,
    };
    let once = if link.single_use {
        format!(" {}", t("It can be used only once."))
    } else {
        String::new()
    };
    let date = i18n::date(link.file.published_at);
    let content = plist::from_bytes::<plist::Dictionary>(&link.file.bytes)
        .ok()
        .and_then(|mut root| root.remove("PayloadContent")?.into_array())
        .unwrap_or_default();
    let remove_first = render::remove_old_first(&content);
    let warning = if remove_first {
        let network = render::has_type(&content, |kind| {
            kind == "com.apple.wifi.managed" || kind.starts_with("com.apple.vpn.managed")
        });
        format!(
            "<div class=\"note\"><h2>{}</h2>\n<p>{}{}</p></div>\n",
            t("Is an older version already installed?"),
            t(
                "Remove it first: Settings, General, “VPN &amp; Device Management”, choose the profile, “Remove Profile”. Otherwise the device may ask for the passwords of the accounts."
            ),
            if network {
                format!(
                    " {}",
                    t(
                        "Its Wi-Fi and VPN are gone until the new version is installed, so make sure that you can open this page without them."
                    )
                )
            } else {
                String::new()
            },
        )
    } else {
        String::new()
    };
    let body = format!(
        r#"<h1>{name}</h1>
<p class="muted">{variant}{version}</p>
<p>{intro}</p>
{warning}<a class="button" href="/p/{token}/profile.mobileconfig">{button}</a>
<ol>
<li>{step1}</li>
<li>{step2}</li>
<li>{step3}</li>
<li>{step4}</li>
</ol>
<div class="note"><h2>{note_title}</h2>
<p>{note1}
{note2}
{note3}</p></div>
<p class="muted" style="margin-top:1rem">{remaining}{once}</p>"#,
        name = escape(&link.file.profile_name),
        variant = match &link.file.variant_name {
            Some(variant) => format!("{} · ", escape(variant)),
            None => String::new(),
        },
        version = tf(
            "Version {number} of {date}",
            &[("number", &link.file.number), ("date", &date)],
        ),
        intro = t("This profile sets up accounts and settings on your iPhone or iPad."),
        token = escape(&token),
        button = t("Download profile"),
        step1 =
            t("Open this page in <strong>Safari</strong>. Other browsers cannot install profiles."),
        step2 = t("Tap “Download profile” and then “Allow”."),
        step3 = t(
            "Open <strong>Settings</strong>. “Profile Downloaded” appears at the very top. If not: General, then “VPN &amp; Device Management”."
        ),
        step4 = t("Tap “Install”, enter your device passcode and confirm."),
        note_title = t("Good to know"),
        note1 = t("iOS shows the profile as “Not Signed”; that is expected here."),
        note2 = t(
            "If “Stolen Device Protection” is turned on, iOS requires a one-hour wait outside familiar locations."
        ),
        note3 = if remove_first {
            ""
        } else {
            t("To update later, simply download the profile again; it replaces the old one.")
        },
        remaining = remaining(link.expires_at),
    );
    page(StatusCode::OK, &link.file.profile_name, &body)
}

/// Delivers the file and counts the download. For a single-use link exactly one download wins.
async fn link_download(State(state): State<AppState>, Path(token): Path<String>) -> Response {
    let link = match open_link(&state, &token).await {
        Ok(link) => link,
        Err(response) => return response,
    };
    let at = now();
    let counted = sqlx::query(
        "UPDATE download_links SET use_count = use_count + 1, last_used_at = ?, last_version = ?
         WHERE id = ? AND revoked_at IS NULL AND expires_at > ? AND (single_use = 0 OR use_count = 0)",
    )
    .bind(at)
    .bind(link.file.number)
    .bind(link.id)
    .bind(at)
    .execute(&state.db)
    .await;
    match counted {
        Err(e) => return ApiError::from(e).into_response(),
        Ok(done) if done.rows_affected() == 0 => {
            return unavailable(StatusCode::GONE, t("It has just been used or has expired."));
        }
        Ok(_) => {}
    }
    let text = tf(
        "Version {number} downloaded via link “{label}”",
        &[("number", &link.file.number), ("label", &link.label)],
    );
    audit::record(
        t("Device (link)"),
        Some((link.profile_id, &link.file.profile_name)),
        &text,
    );
    link.file.into_response()
}
