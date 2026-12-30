//! Localisation. Every user-facing text is written in English in the code and passed through
//! [`t`] or [`tf`] where it leaves the service; the German translations live in `i18n/de_*.rs`.
//!
//! The language is one setting for the whole instance (`CONFETTI_LANG`), not per request: audit entries,
//! the install page for devices and the names inside a generated profile should all agree.

use std::{
    collections::HashMap,
    fmt::Display,
    sync::{
        LazyLock,
        atomic::{AtomicU8, Ordering},
    },
};

use serde::Serializer;

mod de_core;
mod de_delivery;
mod de_more;
mod de_payloads;
mod de_profiles;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    De,
}

impl Lang {
    pub fn parse(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" => Some(Self::En),
            "de" => Some(Self::De),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

/// Sets the language of the instance. Called once at startup.
pub fn set(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::De,
        _ => Lang::En,
    }
}

static DE: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    [
        de_core::DE,
        de_payloads::DE,
        de_more::DE,
        de_profiles::DE,
        de_delivery::DE,
    ]
    .into_iter()
    .flatten()
    .copied()
    .collect()
});

/// The text in the given language; English when there is no translation.
pub fn translate(lang: Lang, text: &'static str) -> &'static str {
    match lang {
        Lang::En => text,
        Lang::De => DE.get(text).copied().unwrap_or(text),
    }
}

/// The text in the language of the instance.
pub fn t(text: &'static str) -> &'static str {
    translate(lang(), text)
}

/// Like [`t`], with `{name}` placeholders filled in after translating.
pub fn tf(template: &'static str, args: &[(&str, &(dyn Display + Sync))]) -> String {
    fill(t(template), args)
}

fn fill(template: &str, args: &[(&str, &(dyn Display + Sync))]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                match args.iter().find(|(key, _)| *key == name) {
                    Some((_, value)) => out.push_str(&value.to_string()),
                    // Not one of ours: keep it as written.
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A calendar day in UTC, written the way the instance language expects: `2026-12-29` or `29.12.2026`.
pub fn date(unix_seconds: i64) -> String {
    // Howard Hinnant's `civil_from_days`.
    let z = unix_seconds.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    match lang() {
        Lang::En => format!("{year}-{month:02}-{day:02}"),
        Lang::De => format!("{day:02}.{month:02}.{year}"),
    }
}

/// `serialize_with` for a text that is translated on its way out.
pub fn ser<S: Serializer>(text: &&'static str, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(t(text))
}

/// `serialize_with` for an optional text.
pub fn ser_opt<S: Serializer>(text: &Option<&'static str>, s: S) -> Result<S::Ok, S::Error> {
    match text {
        Some(text) => s.serialize_some(t(text)),
        None => s.serialize_none(),
    }
}

/// `serialize_with` for the options of a select: the value stays, the label is translated.
pub fn ser_options<S: Serializer>(
    options: &&'static [(&'static str, &'static str)],
    s: S,
) -> Result<S::Ok, S::Error> {
    s.collect_seq(options.iter().map(|(value, label)| (*value, t(label))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled_by_name() {
        let filled = fill(
            "Link “{label}” valid until {date}, {unknown} and {",
            &[("date", &"2026-12-29"), ("label", &"Phone")],
        );
        assert_eq!(
            filled,
            "Link “Phone” valid until 2026-12-29, {unknown} and {"
        );
    }

    #[test]
    fn dates() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(951_782_400), "2000-02-29");
        assert_eq!(date(1_798_502_400), "2026-12-29");
        assert_eq!(date(1_798_588_799), "2026-12-29");
    }

    #[test]
    fn german_falls_back_to_english() {
        assert_eq!(translate(Lang::De, "no such text"), "no such text");
        assert_eq!(translate(Lang::En, "Yes"), "Yes");
    }

    /// A translation must keep the placeholders of its English text, and no English text may be listed twice
    /// with different translations.
    #[test]
    fn german_table_is_consistent() {
        fn names(text: &str) -> Vec<&str> {
            let mut found: Vec<&str> = text
                .split('{')
                .skip(1)
                .filter_map(|part| part.split_once('}').map(|(name, _)| name))
                .collect();
            found.sort_unstable();
            found
        }
        let mut seen: HashMap<&str, &str> = HashMap::new();
        for (english, german) in [
            de_core::DE,
            de_payloads::DE,
            de_more::DE,
            de_profiles::DE,
            de_delivery::DE,
        ]
        .into_iter()
        .flatten()
        {
            assert_eq!(
                names(english),
                names(german),
                "placeholders differ: {english}"
            );
            if let Some(other) = seen.insert(english, german) {
                assert_eq!(other, *german, "two translations for: {english}");
            }
        }
    }
}
