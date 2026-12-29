//! Die unterstützten Payload-Arten: Felder, Formularbeschreibung und Prüfung.
//!
//! Jede Art ist eine Liste von Feldern. Daraus entstehen das Formular in der Oberfläche,
//! die Prüfung beim Speichern und (in `render`) die Schlüssel im Profil. Die Schlüsselnamen
//! folgen Apples Schema (`apple/device-management`, Ordner `mdm/profiles`).

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use serde_json::{Map, Value, json};

mod more;

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Plain,
    /// Servername ohne Schema und Pfad.
    Host,
    /// Adresse mit http:// oder https://.
    HttpUrl,
    /// Beliebige Adresse mit Schema.
    Url,
    Email,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum FileFormat {
    /// X.509-Zertifikat, DER oder PEM; gespeichert wird DER.
    Certificate,
    Pkcs12,
    Png,
    /// TrueType oder OpenType.
    Font,
}

/// Wie ein Wert im Profil steht, wenn er nicht eins zu eins übernommen wird.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Encode {
    Plain,
    /// Ja/Nein als 1/0, eine Auswahl als Zahl.
    Int,
    /// Text als Binärdaten.
    Data,
    /// Einzelwert als Liste mit einem Eintrag.
    Array,
    /// Auswahl als Liste mit einer Zahl.
    IntArray,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Input {
    Text {
        format: Format,
        /// Höchstlänge in Bytes.
        max: usize,
    },
    Number {
        min: i64,
        max: i64,
    },
    Bool,
    /// Auswahl aus (Wert, Beschriftung).
    Select {
        options: &'static [(&'static str, &'static str)],
    },
    /// Nur beschreibbar: wird verschlüsselt gespeichert und nie wieder ausgegeben.
    Secret {
        min: usize,
        max: usize,
    },
    File {
        format: FileFormat,
        accept: &'static str,
        max_bytes: usize,
        /// Der Inhalt ist geheim (zum Beispiel ein privater Schlüssel).
        secret: bool,
    },
    /// Mehrere Texte, im Formular einer je Zeile.
    List {
        format: Format,
        max_items: usize,
    },
    /// Verweis auf einen anderen Inhalt desselben Profils (gespeichert wird dessen UUID).
    Ref {
        kinds: &'static [&'static str],
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub help: Option<&'static str>,
    /// Zwischenüberschrift im Formular; gilt bis zur nächsten.
    pub group: Option<&'static str>,
    pub input: Input,
    pub required: bool,
    pub default: Option<Value>,
    /// Nur sichtbar und wirksam, wenn das genannte Feld einen der Werte hat.
    pub show_if: Option<(&'static str, &'static [&'static str])>,
    /// Mehrzeilige Eingabe.
    pub multiline: bool,
    /// Schlüssel im Profil, mit Punkten für verschachtelte Wörterbücher (`IKEv2.RemoteAddress`);
    /// `0` steht für den einzigen Eintrag einer Liste (`APNs.0.Name`).
    /// Ohne Schlüssel setzt `render` den Wert gesondert um.
    #[serde(skip)]
    pub plist: Option<&'static str>,
    #[serde(skip)]
    pub encode: Encode,
}

impl Field {
    fn new(key: &'static str, label: &'static str, input: Input) -> Self {
        Self {
            key,
            label,
            help: None,
            group: None,
            input,
            required: false,
            default: None,
            show_if: None,
            multiline: false,
            plist: None,
            encode: Encode::Plain,
        }
    }
    fn number(key: &'static str, label: &'static str, min: i64, max: i64) -> Self {
        Self::new(key, label, Input::Number { min, max })
    }
    fn list(key: &'static str, label: &'static str, format: Format) -> Self {
        Self::new(
            key,
            label,
            Input::List {
                format,
                max_items: 50,
            },
        )
    }
    fn reference(key: &'static str, label: &'static str, kinds: &'static [&'static str]) -> Self {
        Self::new(key, label, Input::Ref { kinds })
    }
    /// Ja/Nein, das im Profil als 1 oder 0 steht.
    fn flag(key: &'static str, label: &'static str, default: bool) -> Self {
        Self::bool(key, label, default).encode(Encode::Int)
    }
    fn encode(mut self, encode: Encode) -> Self {
        self.encode = encode;
        self
    }
    fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }
    fn text(key: &'static str, label: &'static str) -> Self {
        Self::formatted(key, label, Format::Plain)
    }
    fn formatted(key: &'static str, label: &'static str, format: Format) -> Self {
        Self::new(key, label, Input::Text { format, max: 1000 })
    }
    fn port(key: &'static str, label: &'static str) -> Self {
        Self::new(key, label, Input::Number { min: 1, max: 65535 })
    }
    fn bool(key: &'static str, label: &'static str, default: bool) -> Self {
        Self::new(key, label, Input::Bool).default(json!(default))
    }
    fn select(
        key: &'static str,
        label: &'static str,
        options: &'static [(&'static str, &'static str)],
        default: &'static str,
    ) -> Self {
        Self::new(key, label, Input::Select { options }).default(json!(default))
    }
    fn secret(key: &'static str, label: &'static str) -> Self {
        Self::new(key, label, Input::Secret { min: 1, max: 1000 })
    }
    fn plist(mut self, key: &'static str) -> Self {
        self.plist = Some(key);
        self
    }
    fn required(mut self) -> Self {
        self.required = true;
        self
    }
    fn help(mut self, text: &'static str) -> Self {
        self.help = Some(text);
        self
    }
    fn group(mut self, title: &'static str) -> Self {
        self.group = Some(title);
        self
    }
    fn default(mut self, value: Value) -> Self {
        self.default = Some(value);
        self
    }
    fn show_if(mut self, field: &'static str, values: &'static [&'static str]) -> Self {
        self.show_if = Some((field, values));
        self
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Kind {
    pub id: &'static str,
    pub label: &'static str,
    /// Gruppe in der Auswahl der Arten.
    pub category: &'static str,
    /// Hinweis über dem Formular, zum Beispiel zu Grenzen am Gerät.
    pub notice: Option<&'static str>,
    /// Feld, dessen Wert den Payload in Listen und am Gerät benennt.
    pub summary: &'static str,
    #[serde(skip)]
    payload_type: &'static str,
    /// Feste Schlüssel der Art, Pfade wie bei `Field::plist`.
    #[serde(skip)]
    pub fixed: Vec<(&'static str, Value)>,
    pub fields: Vec<Field>,
}

impl Kind {
    /// `PayloadType` im Profil. Beim Zertifikat hängt er von der gewählten Rolle ab.
    pub fn payload_type<'a>(&'a self, fields: &'a Map<String, Value>) -> &'a str {
        if self.id == "certificate" || self.id == "raw" {
            let key = if self.id == "raw" {
                "payload_type"
            } else {
                "role"
            };
            fields
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or(self.payload_type)
        } else {
            self.payload_type
        }
    }

    /// Anzeigename des Payloads, etwa „Mail-Konto: Privat".
    pub fn title(&self, fields: &Map<String, Value>) -> String {
        let detail = match fields.get(self.summary) {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Object(file)) => {
                file.get("name").and_then(Value::as_str).map(str::to_owned)
            }
            _ => None,
        };
        match detail {
            Some(d) => format!("{}: {d}", self.label),
            None => self.label.to_owned(),
        }
    }

    pub fn visible(&self, field: &Field, fields: &Map<String, Value>) -> bool {
        let Some((other, values)) = field.show_if else {
            return true;
        };
        // Fehlt der Wert (etwa bei einem älteren Stand), gilt die Voreinstellung des Feldes.
        let fallback = self
            .fields
            .iter()
            .find(|f| f.key == other)
            .and_then(|f| f.default.as_ref());
        let current = match fields.get(other).or(fallback) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Bool(b)) => b.to_string(),
            _ => String::new(),
        };
        values.contains(&current.as_str())
    }
}

const MAIL_AUTH: &[(&str, &str)] = &[
    ("EmailAuthPassword", "Passwort"),
    ("EmailAuthNone", "Keine"),
    ("EmailAuthCRAMMD5", "CRAM-MD5"),
    ("EmailAuthNTLM", "NTLM"),
    ("EmailAuthHTTPMD5", "HTTP-MD5"),
];

const PASSWORD_HELP: &str = "Leer lassen, damit das Gerät bei der Einrichtung danach fragt.";
const HOST_HELP: &str = "Nur der Servername, ohne https:// und ohne Pfad.";

fn dav(
    id: &'static str,
    label: &'static str,
    payload_type: &'static str,
    prefix: &'static str,
) -> Kind {
    // Die Schlüssel beider Arten unterscheiden sich nur im Präfix (CalDAV…, CardDAV…).
    let key =
        |suffix: &str| -> &'static str { Box::leak(format!("{prefix}{suffix}").into_boxed_str()) };
    Kind {
        id,
        label,
        category: "Konten",
        fixed: vec![],
        notice: None,
        summary: "description",
        payload_type,
        fields: vec![
            Field::text("description", "Bezeichnung").plist(key("AccountDescription")),
            Field::formatted("host", "Server", Format::Host)
                .plist(key("HostName"))
                .required()
                .help(HOST_HELP),
            Field::port("port", "Port")
                .plist(key("Port"))
                .help("Leer lassen für den Standardport."),
            Field::bool("ssl", "Verschlüsselte Verbindung (TLS)", true).plist(key("UseSSL")),
            Field::formatted("principal_url", "Principal-URL", Format::HttpUrl)
                .plist(key("PrincipalURL"))
                .help("Nur nötig, wenn der Server sie nicht selbst mitteilt."),
            Field::text("username", "Benutzername").plist(key("Username")),
            Field::secret("password", "Passwort")
                .plist(key("Password"))
                .help(PASSWORD_HELP),
        ],
    }
}

static KINDS: LazyLock<Vec<Kind>> = LazyLock::new(|| {
    vec![
        Kind {
            id: "mail",
            category: "Konten",
            fixed: vec![],
            label: "Mail-Konto",
            notice: None,
            summary: "description",
            payload_type: "com.apple.mail.managed",
            fields: vec![
                Field::text("description", "Bezeichnung").plist("EmailAccountDescription"),
                Field::text("name", "Angezeigter Name")
                    .plist("EmailAccountName")
                    .help("Erscheint als Absender."),
                Field::formatted("email", "E-Mail-Adresse", Format::Email).plist("EmailAddress"),
                Field::select(
                    "account_type",
                    "Kontotyp",
                    &[("EmailTypeIMAP", "IMAP"), ("EmailTypePOP", "POP")],
                    "EmailTypeIMAP",
                )
                .plist("EmailAccountType"),
                Field::formatted("in_host", "Server", Format::Host)
                    .plist("IncomingMailServerHostName")
                    .required()
                    .help(HOST_HELP)
                    .group("Posteingang"),
                Field::port("in_port", "Port")
                    .plist("IncomingMailServerPortNumber")
                    .default(json!(993)),
                Field::bool("in_ssl", "Verschlüsselte Verbindung (TLS)", true)
                    .plist("IncomingMailServerUseSSL"),
                Field::select("in_auth", "Anmeldung", MAIL_AUTH, "EmailAuthPassword")
                    .plist("IncomingMailServerAuthentication"),
                Field::text("in_username", "Benutzername").plist("IncomingMailServerUsername"),
                Field::secret("in_password", "Passwort")
                    .plist("IncomingPassword")
                    .help(PASSWORD_HELP),
                Field::formatted("out_host", "Server", Format::Host)
                    .plist("OutgoingMailServerHostName")
                    .required()
                    .help(HOST_HELP)
                    .group("Postausgang"),
                Field::port("out_port", "Port")
                    .plist("OutgoingMailServerPortNumber")
                    .default(json!(587)),
                Field::bool("out_ssl", "Verschlüsselte Verbindung (TLS)", true)
                    .plist("OutgoingMailServerUseSSL"),
                Field::select("out_auth", "Anmeldung", MAIL_AUTH, "EmailAuthPassword")
                    .plist("OutgoingMailServerAuthentication"),
                Field::text("out_username", "Benutzername").plist("OutgoingMailServerUsername"),
                Field::bool(
                    "out_same_password",
                    "Gleiches Passwort wie beim Posteingang",
                    true,
                )
                .plist("OutgoingPasswordSameAsIncomingPassword"),
                Field::secret("out_password", "Passwort")
                    .plist("OutgoingPassword")
                    .help(PASSWORD_HELP)
                    .show_if("out_same_password", &["false"]),
            ],
        },
        dav(
            "caldav",
            "Kalender (CalDAV)",
            "com.apple.caldav.account",
            "CalDAV",
        ),
        dav(
            "carddav",
            "Kontakte (CardDAV)",
            "com.apple.carddav.account",
            "CardDAV",
        ),
        Kind {
            id: "subscribed_calendar",
            category: "Konten",
            fixed: vec![],
            label: "Kalender-Abo",
            notice: None,
            summary: "description",
            payload_type: "com.apple.subscribedcalendar.account",
            fields: vec![
                Field::text("description", "Bezeichnung").plist("SubCalAccountDescription"),
                Field::formatted("url", "Adresse des Kalenders", Format::HttpUrl)
                    .plist("SubCalAccountHostName")
                    .required()
                    .help("Vollständige Adresse der .ics-Datei."),
                Field::text("username", "Benutzername").plist("SubCalAccountUsername"),
                Field::secret("password", "Passwort").plist("SubCalAccountPassword"),
            ],
        },
        Kind {
            id: "wifi",
            category: "Netz",
            fixed: vec![],
            label: "WLAN",
            notice: Some(
                "Für Netze mit einem gemeinsamen Passwort. Für Firmen-WLAN mit Anmeldung je Nutzer \
                 gibt es die Art „WLAN mit Anmeldung (802.1X)“.",
            ),
            summary: "ssid",
            payload_type: "com.apple.wifi.managed",
            fields: vec![
                Field::new(
                    "ssid",
                    "Netzwerkname (SSID)",
                    Input::Text {
                        format: Format::Plain,
                        max: 32,
                    },
                )
                .plist("SSID_STR")
                .required(),
                Field::select(
                    "encryption",
                    "Sicherheit",
                    &[
                        ("Any", "Automatisch"),
                        ("WPA3", "WPA3"),
                        ("WPA2", "WPA2"),
                        ("WPA", "WPA"),
                        ("None", "Offen, ohne Passwort"),
                    ],
                    "Any",
                )
                .plist("EncryptionType"),
                Field::new("password", "Passwort", Input::Secret { min: 8, max: 64 })
                    .plist("Password")
                    .help("8 bis 63 Zeichen. Leer lassen, damit das Gerät danach fragt.")
                    .show_if("encryption", &["Any", "WPA3", "WPA2", "WPA"]),
                Field::bool("auto_join", "Automatisch verbinden", true).plist("AutoJoin"),
                Field::bool("hidden", "Verstecktes Netz", false).plist("HIDDEN_NETWORK"),
                Field::bool(
                    "disable_mac_randomization",
                    "Private WLAN-Adresse abschalten",
                    false,
                )
                .plist("DisableAssociationMACRandomization")
                .help("Nur nötig, wenn das Netz Geräte an ihrer festen Adresse erkennt."),
            ],
        },
        Kind {
            id: "certificate",
            category: "Zertifikate",
            fixed: vec![],
            label: "Zertifikat",
            notice: Some(
                "Bei einem von Hand installierten Profil muss man einem Stammzertifikat am Gerät \
                 zusätzlich vertrauen: Einstellungen, Allgemein, Info, Zertifikatsvertrauenseinstellungen.",
            ),
            summary: "content",
            payload_type: "com.apple.security.pkcs1",
            fields: vec![
                Field::select(
                    "role",
                    "Art",
                    &[
                        ("com.apple.security.root", "Stammzertifikat (CA)"),
                        (
                            "com.apple.security.pkcs1",
                            "Zwischen- oder Einzelzertifikat",
                        ),
                    ],
                    "com.apple.security.root",
                ),
                Field::new(
                    "content",
                    "Zertifikatsdatei",
                    Input::File {
                        format: FileFormat::Certificate,
                        accept: ".cer,.crt,.pem,.der",
                        max_bytes: 64 * 1024,
                        secret: false,
                    },
                )
                .plist("PayloadContent")
                .required()
                .help("DER oder PEM, ohne privaten Schlüssel."),
            ],
        },
        Kind {
            id: "identity",
            category: "Zertifikate",
            fixed: vec![],
            label: "Identität (Zertifikat mit Schlüssel)",
            notice: None,
            summary: "content",
            payload_type: "com.apple.security.pkcs12",
            fields: vec![
                Field::new(
                    "content",
                    "PKCS#12-Datei",
                    Input::File {
                        format: FileFormat::Pkcs12,
                        accept: ".p12,.pfx",
                        max_bytes: 64 * 1024,
                        secret: true,
                    },
                )
                .plist("PayloadContent")
                .required(),
                Field::secret("password", "Passwort der Datei")
                    .plist("Password")
                    .help(PASSWORD_HELP),
            ],
        },
        Kind {
            id: "web_clip",
            category: "Gerät",
            fixed: vec![],
            label: "Web-Clip",
            notice: None,
            summary: "label",
            payload_type: "com.apple.webClip.managed",
            fields: vec![
                Field::new(
                    "label",
                    "Name auf dem Home-Bildschirm",
                    Input::Text {
                        format: Format::Plain,
                        max: 100,
                    },
                )
                .plist("Label")
                .required(),
                Field::formatted("url", "Adresse", Format::Url)
                    .plist("URL")
                    .required(),
                Field::new(
                    "icon",
                    "Symbol",
                    Input::File {
                        format: FileFormat::Png,
                        accept: ".png,image/png",
                        max_bytes: 256 * 1024,
                        secret: false,
                    },
                )
                .plist("Icon")
                .help("PNG, am besten quadratisch. Ohne Symbol zeigt das Gerät ein weißes Feld."),
                Field::bool("removable", "Darf am Gerät gelöscht werden", true)
                    .plist("IsRemovable"),
                Field::bool("fullscreen", "Ohne Browserleiste öffnen", false).plist("FullScreen"),
            ],
        },
    ]
    .into_iter()
    .chain(more::kinds())
    .collect()
});

pub fn kinds() -> &'static [Kind] {
    &KINDS
}

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

fn error(field: &Field, message: impl Into<String>) -> FieldError {
    FieldError {
        field: field.key.to_owned(),
        message: message.into(),
    }
}

/// Geprüfte Eingabe eines Payloads.
#[derive(Debug, Default)]
pub struct Checked {
    /// Nicht geheime Felder, so wie sie gespeichert werden.
    pub fields: Map<String, Value>,
    /// Geheimnisse, die neu zu setzen sind.
    pub set: HashMap<String, String>,
    /// Geheimnisse, die zu löschen sind.
    pub clear: Vec<String>,
}

/// Prüft und bereinigt die Eingabe. `secrets` enthält je Feld den neuen Wert, `null` zum Löschen
/// oder gar nichts, um das gespeicherte Geheimnis zu behalten. `stored` nennt die Geheimnisse,
/// die es schon gibt.
///
/// `others` nennt die übrigen Inhalte des Profils als (UUID, Art); darauf dürfen Verweise zeigen.
pub fn check(
    kind: &Kind,
    fields: &Map<String, Value>,
    secrets: &Map<String, Value>,
    stored: &HashSet<String>,
    others: &[(String, String)],
) -> Result<Checked, Vec<FieldError>> {
    let mut out = Checked::default();
    let mut errors = Vec::new();

    for field in &kind.fields {
        let is_secret = matches!(
            field.input,
            Input::Secret { .. } | Input::File { secret: true, .. }
        );
        if !kind.visible(field, &out.fields) {
            // Ein ausgeblendetes Feld wirkt nicht; ein altes Geheimnis dazu wird entfernt.
            if is_secret && stored.contains(field.key) {
                out.clear.push(field.key.to_owned());
            }
            continue;
        }
        let given = fields.get(field.key).filter(|v| !v.is_null());
        let result = match field.input {
            Input::Text { format, max } => check_text(field, given, format, max).map(|v| (v, None)),
            Input::List { format, max_items } => {
                check_list(field, given, format, max_items).map(|v| (v, None))
            }
            Input::Ref { kinds } => match given {
                None => Ok((None, None)),
                Some(Value::String(s)) if s.is_empty() => Ok((None, None)),
                Some(Value::String(s))
                    if others
                        .iter()
                        .any(|(uuid, kind)| uuid == s && kinds.contains(&kind.as_str())) =>
                {
                    Ok((Some(json!(s)), None))
                }
                Some(_) => Err(error(
                    field,
                    "Der gewählte Inhalt gehört nicht mehr zu diesem Profil.",
                )),
            },
            Input::Number { min, max } => check_number(field, given, min, max).map(|v| (v, None)),
            Input::Bool => match given {
                None => Ok((field.default.clone(), None)),
                Some(Value::Bool(b)) => Ok((Some(json!(b)), None)),
                Some(_) => Err(error(field, "Ja oder Nein erwartet.")),
            },
            Input::Select { options } => match given.or(field.default.as_ref()) {
                Some(Value::String(s)) if options.iter().any(|(value, _)| value == s) => {
                    Ok((Some(json!(s)), None))
                }
                None => Err(error(field, "Bitte auswählen.")),
                Some(_) => Err(error(field, "Unbekannte Auswahl.")),
            },
            Input::Secret { min, max } => match secrets.get(field.key) {
                None => Ok((None, None)),
                Some(Value::Null) => Ok((None, Some(None))),
                // Ein leeres Feld im Formular heißt „nicht ändern".
                Some(Value::String(s)) if s.is_empty() => Ok((None, None)),
                Some(Value::String(s)) => {
                    let n = s.chars().count();
                    if n < min || n > max {
                        Err(error(field, format!("Zwischen {min} und {max} Zeichen.")))
                    } else {
                        Ok((None, Some(Some(s.clone()))))
                    }
                }
                Some(_) => Err(error(field, "Text erwartet.")),
            },
            Input::File {
                format,
                max_bytes,
                secret: false,
                ..
            } => match given {
                None => Ok((None, None)),
                Some(value) => check_file(field, value, format, max_bytes)
                    .map(|(name, data)| (Some(json!({ "name": name, "data": data })), None)),
            },
            Input::File {
                format,
                max_bytes,
                secret: true,
                ..
            } => match secrets.get(field.key) {
                Some(Value::Null) => Ok((None, Some(None))),
                Some(value) => check_file(field, value, format, max_bytes)
                    .map(|(name, data)| (Some(json!({ "name": name })), Some(Some(data)))),
                // Kein neuer Inhalt: der gespeicherte bleibt, samt seinem Dateinamen.
                None if stored.contains(field.key) => {
                    let name = given
                        .and_then(|v| v.get("name"))
                        .and_then(Value::as_str)
                        .map(clean_file_name)
                        .unwrap_or_else(|| "datei".into());
                    Ok((Some(json!({ "name": name })), None))
                }
                None => Ok((None, None)),
            },
        };
        match result {
            Err(e) => errors.push(e),
            Ok((value, secret)) => {
                let present = if is_secret {
                    match &secret {
                        Some(new) => new.is_some(),
                        None => stored.contains(field.key),
                    }
                } else {
                    value.is_some()
                };
                if field.required && !present {
                    errors.push(error(field, "Pflichtfeld."));
                }
                if let Some(value) = value {
                    out.fields.insert(field.key.to_owned(), value);
                }
                match secret {
                    Some(Some(new)) => {
                        out.set.insert(field.key.to_owned(), new);
                    }
                    Some(None) if stored.contains(field.key) => {
                        out.clear.push(field.key.to_owned())
                    }
                    _ => {}
                }
            }
        }
    }

    if kind.id == "raw" {
        // Die Art des Payloads steht im XML; gemerkt wird sie für Listen und Vorschau.
        let payload_type = match out.set.get("xml") {
            Some(xml) => parse_raw(xml).map(|(payload_type, _)| payload_type),
            None => match fields.get("payload_type") {
                Some(Value::String(s))
                    if !s.is_empty()
                        && s.len() <= 200
                        && s.chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) =>
                {
                    Ok(s.clone())
                }
                _ => Err("Bitte den Inhalt neu einfügen.".to_owned()),
            },
        };
        match payload_type {
            Ok(payload_type) => {
                out.fields
                    .insert("payload_type".into(), json!(payload_type));
            }
            Err(message) if !errors.iter().any(|e| e.field == "xml") => errors.push(FieldError {
                field: "xml".into(),
                message,
            }),
            Err(_) => {}
        }
    }

    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

/// Liest einen rohen Payload: ein einzelnes `<dict>` (auch als ganzes Plist-Dokument) mit `PayloadType`.
pub fn parse_raw(xml: &str) -> Result<(String, plist::Dictionary), String> {
    let text = xml.trim();
    let document =
        if text.starts_with("<?xml") || text.starts_with("<plist") || text.starts_with("<!DOCTYPE")
        {
            text.to_owned()
        } else {
            format!("<plist version=\"1.0\">{text}</plist>")
        };
    let value = plist::Value::from_reader_xml(document.as_bytes())
        .map_err(|e| format!("Kein gültiges Plist-XML: {e}"))?;
    let dict = value
        .into_dictionary()
        .ok_or("Erwartet wird ein einzelnes <dict> mit den Schlüsseln des Payloads.")?;
    let payload_type = match dict.get("PayloadType").and_then(plist::Value::as_string) {
        Some("Configuration") => {
            return Err(
                "Das ist ein ganzes Profil. Dafür gibt es „Importieren“ in der Profilliste.".into(),
            );
        }
        Some(t) if !t.is_empty() => t.to_owned(),
        _ => return Err("Der Schlüssel PayloadType fehlt.".into()),
    };
    Ok((payload_type, dict))
}

/// Die Platzhalter `{{name}}` in einem Text, in der Reihenfolge ihres Auftretens.
pub fn placeholders(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let key = &after[..end];
        if valid_variable(key) {
            found.push(key);
            rest = &after[end + 2..];
        } else {
            rest = after;
        }
    }
    found
}

/// Namen von Platzhaltern: Kleinbuchstaben, Ziffern und Unterstrich, höchstens 30 Zeichen.
pub fn valid_variable(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 30
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Ersetzt Platzhalter durch die Werte einer Variante. Unbekannte bleiben stehen.
pub fn fill(text: &str, values: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        match after.find("}}").map(|end| (&after[..end], end)) {
            Some((key, end)) if values.contains_key(key) => {
                out.push_str(&rest[..start]);
                out.push_str(&values[key]);
                rest = &after[end + 2..];
            }
            _ => {
                out.push_str(&rest[..start + 2]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn check_text(
    field: &Field,
    given: Option<&Value>,
    format: Format,
    max: usize,
) -> Result<Option<Value>, FieldError> {
    let text = match given {
        None => return Ok(None),
        Some(Value::String(s)) => s.trim(),
        Some(_) => return Err(error(field, "Text erwartet.")),
    };
    if text.is_empty() {
        return Ok(None);
    }
    if text.len() > max {
        return Err(error(field, format!("Höchstens {max} Zeichen.")));
    }
    if text.chars().any(char::is_control) {
        return Err(error(field, "Enthält unzulässige Steuerzeichen."));
    }
    // Mit Platzhalter steht der endgültige Wert erst je Variante fest.
    if !placeholders(text).is_empty() {
        return Ok(Some(json!(text)));
    }
    let problem = match format {
        Format::Plain => None,
        Format::Host => {
            let ok = text.len() <= 253
                && text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':' | '[' | ']'));
            (!ok).then_some(HOST_HELP)
        }
        Format::HttpUrl => {
            let ok = url::Url::parse(text)
                .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some());
            (!ok).then_some("Vollständige Adresse mit http:// oder https:// erwartet.")
        }
        Format::Url => url::Url::parse(text)
            .is_err()
            .then_some("Vollständige Adresse erwartet, zum Beispiel https://example.org."),
        Format::Email => {
            let ok = match text.split_once('@') {
                Some((local, domain)) => {
                    !local.is_empty()
                        && domain.contains('.')
                        && !domain.contains('@')
                        && !text.contains(char::is_whitespace)
                }
                None => false,
            };
            (!ok).then_some("Keine gültige E-Mail-Adresse.")
        }
    };
    match problem {
        Some(message) => Err(error(field, message)),
        None => Ok(Some(json!(text))),
    }
}

fn check_list(
    field: &Field,
    given: Option<&Value>,
    format: Format,
    max_items: usize,
) -> Result<Option<Value>, FieldError> {
    let items: Vec<Value> = match given {
        None => return Ok(None),
        Some(Value::Array(items)) => items.clone(),
        Some(Value::String(text)) => text.lines().map(|l| json!(l)).collect(),
        Some(_) => return Err(error(field, "Liste erwartet.")),
    };
    let mut out = Vec::new();
    for item in &items {
        if let Some(value) = check_text(field, Some(item), format, 253)?
            && !out.contains(&value)
        {
            out.push(value);
        }
    }
    if out.len() > max_items {
        return Err(error(field, format!("Höchstens {max_items} Einträge.")));
    }
    Ok((!out.is_empty()).then_some(Value::Array(out)))
}

fn check_number(
    field: &Field,
    given: Option<&Value>,
    min: i64,
    max: i64,
) -> Result<Option<Value>, FieldError> {
    let number = match given {
        None => return Ok(None),
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) if s.trim().is_empty() => return Ok(None),
        Some(Value::String(s)) => s.trim().parse().ok(),
        Some(_) => None,
    };
    match number {
        Some(n) if (min..=max).contains(&n) => Ok(Some(json!(n))),
        _ => Err(error(
            field,
            format!("Ganze Zahl zwischen {min} und {max} erwartet."),
        )),
    }
}

fn clean_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base.chars().filter(|c| !c.is_control()).take(100).collect();
    if clean.trim().is_empty() {
        "datei".into()
    } else {
        clean.trim().to_owned()
    }
}

/// Prüft eine hochgeladene Datei (`{name, data}` mit Base64) und liefert Name und Base64 des Inhalts.
fn check_file(
    field: &Field,
    value: &Value,
    format: FileFormat,
    max_bytes: usize,
) -> Result<(String, String), FieldError> {
    let name = value.get("name").and_then(Value::as_str).unwrap_or("");
    let data = value
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(|| error(field, "Datei fehlt."))?;
    let mut bytes = STANDARD
        .decode(data)
        .map_err(|_| error(field, "Die Datei konnte nicht gelesen werden."))?;
    if bytes.len() > max_bytes {
        return Err(error(
            field,
            format!("Die Datei ist größer als {} kB.", max_bytes / 1024),
        ));
    }
    let ok = match format {
        FileFormat::Certificate => {
            if let Some(der) = pem_certificate(&bytes) {
                bytes = der;
            }
            bytes.first() == Some(&0x30)
        }
        FileFormat::Pkcs12 => bytes.first() == Some(&0x30),
        FileFormat::Png => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        FileFormat::Font => [&b"\x00\x01\x00\x00"[..], b"OTTO", b"true", b"ttcf"]
            .iter()
            .any(|magic| bytes.starts_with(magic)),
    };
    if !ok {
        let expected = match format {
            FileFormat::Certificate => "Kein Zertifikat im DER- oder PEM-Format.",
            FileFormat::Pkcs12 => "Keine PKCS#12-Datei.",
            FileFormat::Png => "Kein PNG-Bild.",
            FileFormat::Font => "Keine Schrift im Format TrueType oder OpenType.",
        };
        return Err(error(field, expected));
    }
    Ok((clean_file_name(name), STANDARD.encode(bytes)))
}

/// Holt das erste Zertifikat aus einer PEM-Datei.
fn pem_certificate(bytes: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let start = text.find("-----BEGIN CERTIFICATE-----")? + "-----BEGIN CERTIFICATE-----".len();
    let end = start + text[start..].find("-----END CERTIFICATE-----")?;
    let body: String = text[start..end]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    STANDARD.decode(body).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    /// Die meisten Prüfungen brauchen keine Verweise auf andere Inhalte.
    fn check(
        kind: &Kind,
        fields: &Map<String, Value>,
        secrets: &Map<String, Value>,
        stored: &HashSet<String>,
    ) -> Result<Checked, Vec<FieldError>> {
        super::check(kind, fields, secrets, stored, &[])
    }

    fn fields_of(errors: Vec<FieldError>) -> Vec<String> {
        errors.into_iter().map(|e| e.field).collect()
    }

    #[test]
    fn arten_sind_stimmig() {
        let mut ids = HashSet::new();
        for kind in kinds() {
            assert!(ids.insert(kind.id), "doppelte Art {}", kind.id);
            let mut keys = HashSet::new();
            for (i, field) in kind.fields.iter().enumerate() {
                assert!(
                    keys.insert(field.key),
                    "{}: doppeltes Feld {}",
                    kind.id,
                    field.key
                );
                if let Some((other, _)) = field.show_if {
                    // Die Bedingung muss auf ein früheres Feld zeigen, sonst ist sie beim Prüfen noch unbekannt.
                    assert!(
                        kind.fields[..i].iter().any(|f| f.key == other),
                        "{}: {} hängt von späterem Feld ab",
                        kind.id,
                        field.key
                    );
                }
            }
            assert!(keys.contains(kind.summary), "{}: Titel-Feld fehlt", kind.id);
            let mut paths = HashSet::new();
            for field in &kind.fields {
                if let Some(path) = field.plist {
                    assert!(paths.insert(path), "{}: Schlüssel {path} doppelt", kind.id);
                }
                if let Input::Ref { kinds } = field.input {
                    for target in kinds {
                        assert!(
                            super::kind(target).is_some(),
                            "{}: Art {target} fehlt",
                            kind.id
                        );
                    }
                }
            }
            for (path, _) in &kind.fixed {
                assert!(
                    paths.insert(path),
                    "{}: fester Schlüssel {path} doppelt",
                    kind.id
                );
            }
            assert!(!kind.category.is_empty());
        }
    }

    #[test]
    fn listen_und_verweise() {
        let dns = kind("dns").unwrap();
        let ok = check(
            dns,
            &obj(json!({ "protocol": "TLS", "server_name": "dns.example.org", "server_url": "wirkt nicht",
                         "addresses": " 192.0.2.1 \n\n192.0.2.1\n2001:db8::1 ", "match_domains": [] })),
            &Map::new(),
            &HashSet::new(),
        )
        .unwrap();
        // Text mit Zeilen wird zur Liste, ohne Leerzeilen und Dubletten; eine leere Liste entfällt.
        assert_eq!(ok.fields["addresses"], json!(["192.0.2.1", "2001:db8::1"]));
        assert!(!ok.fields.contains_key("match_domains"));
        assert!(!ok.fields.contains_key("server_url"));
        let bad = check(
            dns,
            &obj(json!({ "protocol": "TLS", "addresses": ["kein host!"] })),
            &Map::new(),
            &HashSet::new(),
        )
        .unwrap_err();
        assert_eq!(fields_of(bad), ["server_name", "addresses"]);

        let vpn = kind("vpn_ikev2").unwrap();
        let base = json!({ "name": "Büro", "server": "vpn.example.org", "remote_id": "vpn.example.org",
                           "local_id": "erika", "auth": "Certificate", "identity": "U-1" });
        let others = [
            ("U-1".to_owned(), "identity".to_owned()),
            ("U-2".to_owned(), "certificate".to_owned()),
        ];
        let ok = super::check(
            vpn,
            &obj(base.clone()),
            &Map::new(),
            &HashSet::new(),
            &others,
        )
        .unwrap();
        assert_eq!(ok.fields["identity"], "U-1");
        // Ein Verweis auf die falsche Art oder ins Leere zählt nicht; als Pflichtfeld fehlt er dann.
        let mut wrong = obj(base);
        wrong.insert("identity".into(), json!("U-2"));
        let errors = super::check(vpn, &wrong, &Map::new(), &HashSet::new(), &others).unwrap_err();
        assert_eq!(fields_of(errors), ["identity"]);
        wrong.remove("identity");
        let errors = super::check(vpn, &wrong, &Map::new(), &HashSet::new(), &others).unwrap_err();
        assert_eq!(fields_of(errors), ["identity"]);
    }

    #[test]
    fn mail_pflichtfelder_und_voreinstellungen() {
        let kind = kind("mail").unwrap();
        let errors = check(kind, &Map::new(), &Map::new(), &HashSet::new()).unwrap_err();
        assert_eq!(fields_of(errors), ["in_host", "out_host"]);

        let ok = check(
            kind,
            &obj(json!({ "in_host": " imap.example.org ", "out_host": "smtp.example.org", "unbekannt": 1 })),
            &obj(json!({ "in_password": "geheim", "out_password": "wirkt nicht" })),
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(ok.fields["in_host"], "imap.example.org");
        // Die Voreinstellung eines Ports füllt nur das Formular vor; ohne Angabe gilt der Standard des Geräts.
        assert!(!ok.fields.contains_key("in_port"));
        assert_eq!(ok.fields["out_same_password"], true);
        assert_eq!(ok.fields["account_type"], "EmailTypeIMAP");
        assert!(!ok.fields.contains_key("unbekannt"));
        // Das Ausgangspasswort ist ausgeblendet, solange das Eingangspasswort mitgilt.
        assert_eq!(ok.set.keys().collect::<Vec<_>>(), ["in_password"]);
    }

    #[test]
    fn formate_werden_geprueft() {
        let kind = kind("mail").unwrap();
        let errors = check(
            kind,
            &obj(json!({
                "in_host": "https://imap.example.org/", "out_host": "smtp.example.org",
                "email": "kein-at", "in_port": 70000, "account_type": "EmailTypeFax", "in_ssl": "ja"
            })),
            &Map::new(),
            &HashSet::new(),
        )
        .unwrap_err();
        assert_eq!(
            fields_of(errors),
            ["email", "account_type", "in_host", "in_port", "in_ssl"]
        );

        let abo = super::kind("subscribed_calendar").unwrap();
        assert!(
            check(
                abo,
                &obj(json!({ "url": "webcal.example.org/a.ics" })),
                &Map::new(),
                &HashSet::new()
            )
            .is_err()
        );
        assert!(
            check(
                abo,
                &obj(json!({ "url": "https://example.org/a.ics" })),
                &Map::new(),
                &HashSet::new()
            )
            .is_ok()
        );
    }

    #[test]
    fn geheimnis_behalten_setzen_loeschen() {
        let kind = kind("caldav").unwrap();
        let fields = obj(json!({ "host": "dav.example.org" }));
        let stored = HashSet::from(["password".to_owned()]);

        let keep = check(kind, &fields, &Map::new(), &stored).unwrap();
        assert!(keep.set.is_empty() && keep.clear.is_empty());
        let empty = check(kind, &fields, &obj(json!({ "password": "" })), &stored).unwrap();
        assert!(empty.set.is_empty() && empty.clear.is_empty());
        let set = check(kind, &fields, &obj(json!({ "password": "neu" })), &stored).unwrap();
        assert_eq!(set.set["password"], "neu");
        let clear = check(kind, &fields, &obj(json!({ "password": null })), &stored).unwrap();
        assert_eq!(clear.clear, ["password"]);
        // Ein Geheimnis steht nie in den gewöhnlichen Feldern, auch wenn es dort geschickt wird.
        let smuggled = check(
            kind,
            &obj(json!({ "host": "dav.example.org", "password": "x" })),
            &Map::new(),
            &stored,
        )
        .unwrap();
        assert!(!smuggled.fields.contains_key("password"));
    }

    #[test]
    fn wlan_passwort_nur_mit_verschluesselung() {
        let kind = kind("wifi").unwrap();
        let short = check(
            kind,
            &obj(json!({ "ssid": "Zuhause" })),
            &obj(json!({ "password": "kurz" })),
            &HashSet::new(),
        );
        assert_eq!(fields_of(short.unwrap_err()), ["password"]);

        let stored = HashSet::from(["password".to_owned()]);
        let open = check(
            kind,
            &obj(json!({ "ssid": "Gast", "encryption": "None" })),
            &Map::new(),
            &stored,
        )
        .unwrap();
        assert_eq!(open.clear, ["password"]);

        let long = "x".repeat(33);
        assert!(
            check(
                kind,
                &obj(json!({ "ssid": long })),
                &Map::new(),
                &HashSet::new()
            )
            .is_err()
        );
    }

    #[test]
    fn zertifikat_pem_wird_der() {
        let kind = kind("certificate").unwrap();
        let der = [0x30u8, 0x03, 0x02, 0x01, 0x01];
        let pem = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            STANDARD.encode(der)
        );
        let file = json!({ "name": "C:\\pfad\\ca.pem", "data": STANDARD.encode(pem) });
        let ok = check(
            kind,
            &obj(json!({ "content": file })),
            &Map::new(),
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(ok.fields["content"]["name"], "ca.pem");
        assert_eq!(ok.fields["content"]["data"], STANDARD.encode(der));
        assert_eq!(kind.payload_type(&ok.fields), "com.apple.security.root");

        let junk = json!({ "name": "x.cer", "data": STANDARD.encode("kein zertifikat") });
        assert!(
            check(
                kind,
                &obj(json!({ "content": junk })),
                &Map::new(),
                &HashSet::new()
            )
            .is_err()
        );
        assert!(check(kind, &Map::new(), &Map::new(), &HashSet::new()).is_err());
    }

    #[test]
    fn identitaet_inhalt_ist_geheim() {
        let kind = kind("identity").unwrap();
        let file = json!({ "name": "ich.p12", "data": STANDARD.encode([0x30u8, 0x00]) });
        let ok = check(
            kind,
            &Map::new(),
            &obj(json!({ "content": file })),
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(ok.fields["content"], json!({ "name": "ich.p12" }));
        assert!(ok.set.contains_key("content"));

        // Beim nächsten Speichern ohne neue Datei bleibt der Inhalt, und er ist weiter Pflicht.
        let stored = HashSet::from(["content".to_owned()]);
        let again = check(
            kind,
            &obj(json!({ "content": { "name": "ich.p12" } })),
            &Map::new(),
            &stored,
        )
        .unwrap();
        assert!(again.set.is_empty());
        assert_eq!(again.fields["content"]["name"], "ich.p12");
        assert!(check(kind, &Map::new(), &obj(json!({ "content": null })), &stored).is_err());
    }
}
