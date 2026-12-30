//! Audit trail: who changed, published or downloaded what.
//!
//! Entries are not stored. They go to the log at level `info` under the target `confetti::audit`, so that
//! `CONFETTI_LOG` can show or hide them on their own, e.g. `CONFETTI_LOG=warn,confetti::audit=info`.
//! The texts never contain passwords and never the token of a link.

/// Writes an entry. `profile` is the ID and name of the profile concerned. `text` is in the language
/// of the instance: build it with `i18n::t`/`tf`.
pub fn record(actor: &str, profile: Option<(i64, &str)>, text: &str) {
    match profile {
        Some((id, name)) => tracing::info!(
            target: "confetti::audit",
            actor,
            profile_id = id,
            profile = name,
            "{text}"
        ),
        None => tracing::info!(target: "confetti::audit", actor, "{text}"),
    }
}
