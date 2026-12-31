//! The supported payload kinds: fields, form description and validation.
//!
//! Every kind is a list of fields. They drive the form in the UI, the validation on save and
//! (in `render`) the keys in the profile. The key names follow Apple's schema
//! (`apple/device-management`, folder `mdm/profiles`).
//!
//! Labels, help texts and messages are written in English here and translated on their way out.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::{
    declarations,
    i18n::{t, tf},
};

mod more;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Plain,
    /// Server name without scheme and path.
    Host,
    /// Address with http:// or https://.
    HttpUrl,
    /// Any address with a scheme.
    Url,
    Email,
    /// Part of a certificate subject, such as `CN=robin`.
    Subject,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileFormat {
    /// X.509 certificate, DER or PEM; stored as DER.
    Certificate,
    Pkcs12,
    Png,
    /// TrueType or OpenType.
    Font,
}

/// How a value is written to the profile when it is not taken over as is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Encode {
    Plain,
    /// Yes/no as 1/0, a selection as a number.
    Int,
    /// Text as binary data.
    Data,
    /// A single value as a list with one entry.
    Array,
    /// A selection as a list with one number.
    IntArray,
    /// A list of `CN=robin` as an X.500 name: `[[["CN", "robin"]], …]`.
    Subject,
}

#[derive(Clone, Copy, Debug, Serialize, utoipa::ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Input {
    Text {
        format: Format,
        /// Maximum length in bytes.
        max: usize,
    },
    Number {
        min: i64,
        max: i64,
    },
    Bool,
    /// Selection from (value, label).
    Select {
        #[serde(serialize_with = "crate::i18n::ser_options")]
        #[schema(value_type = Vec<Vec<String>>)]
        options: &'static [(&'static str, &'static str)],
    },
    /// Write-only: stored encrypted and never returned again.
    Secret {
        min: usize,
        max: usize,
    },
    File {
        format: FileFormat,
        accept: &'static str,
        max_bytes: usize,
        /// The content is secret (for example a private key).
        secret: bool,
    },
    /// Several texts, one per line in the form.
    List {
        format: Format,
        max_items: usize,
    },
    /// Reference to another payload of the same profile (its UUID is stored).
    Ref {
        kinds: &'static [&'static str],
    },
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema)]
pub struct Field {
    pub key: &'static str,
    #[serde(serialize_with = "crate::i18n::ser")]
    pub label: &'static str,
    #[serde(serialize_with = "crate::i18n::ser_opt")]
    pub help: Option<&'static str>,
    /// Subheading in the form; applies until the next one.
    #[serde(serialize_with = "crate::i18n::ser_opt")]
    pub group: Option<&'static str>,
    pub input: Input,
    pub required: bool,
    /// Rarely needed. The form shows it under “Advanced”; it works like any other field.
    pub advanced: bool,
    pub default: Option<Value>,
    /// Only visible and effective when the named field has one of the values: `[field, [values]]`.
    #[schema(value_type = Option<Value>)]
    pub show_if: Option<(&'static str, &'static [&'static str])>,
    /// The file can be fetched from the address in the named field (`POST /api/web-clip-icon`).
    pub fetch_from: Option<&'static str>,
    /// Multi-line input.
    pub multiline: bool,
    /// Key in the profile, with dots for nested dictionaries (`IKEv2.RemoteAddress`);
    /// `0` stands for the only entry of a list (`APNs.0.Name`).
    /// Without a key, `render` handles the value separately.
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
            advanced: false,
            default: None,
            show_if: None,
            fetch_from: None,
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
    /// Yes/no that is written to the profile as 1 or 0.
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
    fn advanced(mut self) -> Self {
        self.advanced = true;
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
    fn fetch_from(mut self, field: &'static str) -> Self {
        self.fetch_from = Some(field);
        self
    }
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema)]
pub struct Kind {
    pub id: &'static str,
    #[serde(serialize_with = "crate::i18n::ser")]
    pub label: &'static str,
    /// Group in the kind picker.
    #[serde(serialize_with = "crate::i18n::ser")]
    pub category: &'static str,
    /// The same group as a fixed word that does not change with the language: `accounts`, `network`,
    /// `certificates`, `device` or `other`. The interface picks colour and icon by it.
    pub group: &'static str,
    /// Note above the form, for example about limits on the device.
    #[serde(serialize_with = "crate::i18n::ser_opt")]
    pub notice: Option<&'static str>,
    /// Key of the field whose value names the payload in lists and on the device.
    pub summary: &'static str,
    /// For a kind that iOS takes as a declaration, the type of the declaration.
    #[serde(skip)]
    payload_type: &'static str,
    /// Fixed keys of the kind, paths as in `Field::plist`.
    #[serde(skip)]
    pub fixed: Vec<(&'static str, Value)>,
    pub fields: Vec<Field>,
}

impl Kind {
    /// Type of the declaration if iOS takes the kind as one; its fields then name keys of the declaration.
    pub fn declaration(&self) -> Option<&'static str> {
        self.payload_type
            .starts_with(declarations::CONFIGURATION)
            .then_some(self.payload_type)
    }

    /// `PayloadType` in the profile. For a certificate it depends on the chosen role.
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
        } else if self.declaration().is_some() {
            declarations::PAYLOAD_TYPE
        } else {
            self.payload_type
        }
    }

    /// Display name of the payload in the instance language, such as “Mail account: Private”.
    pub fn title(&self, fields: &Map<String, Value>) -> String {
        let detail = match fields.get(self.summary) {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Object(file)) => {
                file.get("name").and_then(Value::as_str).map(str::to_owned)
            }
            _ => None,
        };
        match detail {
            Some(d) => format!("{}: {d}", t(self.label)),
            None => t(self.label).to_owned(),
        }
    }

    pub fn visible(&self, field: &Field, fields: &Map<String, Value>) -> bool {
        let Some((other, values)) = field.show_if else {
            return true;
        };
        // If the value is missing (for example in an older version), the default of the field applies.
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
    ("EmailAuthPassword", "Password"),
    ("EmailAuthNone", "None"),
    ("EmailAuthCRAMMD5", "CRAM-MD5"),
    ("EmailAuthNTLM", "NTLM"),
    ("EmailAuthHTTPMD5", "HTTP-MD5"),
];

const PASSWORD_HELP: &str = "Leave empty to have the device ask for it during setup.";
const HOST_HELP: &str = "Server name only, without https:// and without a path.";

fn dav(
    id: &'static str,
    label: &'static str,
    payload_type: &'static str,
    prefix: &'static str,
) -> Kind {
    // The keys of the two kinds differ only in their prefix (CalDAV…, CardDAV…).
    let key =
        |suffix: &str| -> &'static str { Box::leak(format!("{prefix}{suffix}").into_boxed_str()) };
    Kind {
        id,
        label,
        category: "Accounts",
        group: "accounts",
        fixed: vec![],
        notice: None,
        summary: "description",
        payload_type,
        fields: vec![
            Field::text("description", "Label").plist(key("AccountDescription")),
            Field::formatted("host", "Server", Format::Host)
                .plist(key("HostName"))
                .required()
                .help(HOST_HELP),
            Field::port("port", "Port")
                .advanced()
                .plist(key("Port"))
                .help("Leave empty for the default port."),
            Field::bool("ssl", "Encrypted connection (TLS)", true).plist(key("UseSSL")),
            Field::formatted("principal_url", "Principal URL", Format::HttpUrl)
                .advanced()
                .plist(key("PrincipalURL"))
                .help("Only needed if the server does not announce it itself."),
            Field::text("username", "User name").plist(key("Username")),
            Field::secret("password", "Password")
                .plist(key("Password"))
                .help(PASSWORD_HELP),
            more::account_vpn(),
        ],
    }
}

static KINDS: LazyLock<Vec<Kind>> = LazyLock::new(|| {
    vec![
        Kind {
            id: "mail",
            category: "Accounts",
            group: "accounts",
            fixed: vec![],
            label: "Mail account",
            notice: None,
            summary: "description",
            payload_type: "com.apple.mail.managed",
            fields: vec![
                Field::text("description", "Label").plist("EmailAccountDescription"),
                Field::text("name", "Display name")
                    .plist("EmailAccountName")
                    .help("Shown as the sender."),
                Field::formatted("email", "Email address", Format::Email).plist("EmailAddress"),
                Field::select(
                    "account_type",
                    "Account type",
                    &[("EmailTypeIMAP", "IMAP"), ("EmailTypePOP", "POP")],
                    "EmailTypeIMAP",
                ).advanced()
                .plist("EmailAccountType"),
                Field::formatted("in_host", "Server", Format::Host)
                    .plist("IncomingMailServerHostName")
                    .required()
                    .help(HOST_HELP)
                    .group("Incoming mail"),
                Field::port("in_port", "Port")
                    .plist("IncomingMailServerPortNumber")
                    .default(json!(993)),
                Field::bool("in_ssl", "Encrypted connection (TLS)", true)
                    .plist("IncomingMailServerUseSSL"),
                Field::select("in_auth", "Sign-in", MAIL_AUTH, "EmailAuthPassword").advanced()
                    .plist("IncomingMailServerAuthentication"),
                Field::text("in_username", "User name").plist("IncomingMailServerUsername"),
                Field::text("in_path_prefix", "IMAP path prefix").advanced()
                    .plist("IncomingMailServerIMAPPathPrefix")
                    .help("Rarely needed, for example INBOX.")
                    .show_if("account_type", &["EmailTypeIMAP"]),
                Field::secret("in_password", "Password")
                    .plist("IncomingPassword")
                    .help(PASSWORD_HELP),
                Field::formatted("out_host", "Server", Format::Host)
                    .plist("OutgoingMailServerHostName")
                    .required()
                    .help(HOST_HELP)
                    .group("Outgoing mail"),
                Field::port("out_port", "Port")
                    .plist("OutgoingMailServerPortNumber")
                    .default(json!(587)),
                Field::bool("out_ssl", "Encrypted connection (TLS)", true)
                    .plist("OutgoingMailServerUseSSL"),
                Field::select("out_auth", "Sign-in", MAIL_AUTH, "EmailAuthPassword").advanced()
                    .plist("OutgoingMailServerAuthentication"),
                Field::text("out_username", "User name").plist("OutgoingMailServerUsername"),
                Field::bool(
                    "out_same_password",
                    "Same password as for incoming mail",
                    true,
                )
                .plist("OutgoingPasswordSameAsIncomingPassword"),
                Field::secret("out_password", "Password")
                    .plist("OutgoingPassword")
                    .help(PASSWORD_HELP)
                    .show_if("out_same_password", &["false"]),
                Field::bool(
                    "prevent_move",
                    "Do not allow moving mail to other accounts",
                    false,
                ).advanced()
                .plist("PreventMove")
                .group("Rules"),
                more::prevent_app_sheet(),
                more::exclude_recents(),
                Field::bool("mail_drop", "Allow Mail Drop", false).advanced().plist("allowMailDrop"),
            ]
            .into_iter()
            .chain(more::smime())
            .chain([more::account_vpn()])
            .collect(),
        },
        dav(
            "caldav",
            "Calendar (CalDAV)",
            "com.apple.caldav.account",
            "CalDAV",
        ),
        dav(
            "carddav",
            "Contacts (CardDAV)",
            "com.apple.carddav.account",
            "CardDAV",
        ),
        Kind {
            id: "subscribed_calendar",
            category: "Accounts",
            group: "accounts",
            fixed: vec![],
            label: "Calendar subscription",
            notice: None,
            summary: "description",
            payload_type: "com.apple.subscribedcalendar.account",
            fields: vec![
                Field::text("description", "Label").plist("SubCalAccountDescription"),
                Field::formatted("url", "Calendar address", Format::HttpUrl)
                    .plist("SubCalAccountHostName")
                    .required()
                    .help("Full address of the .ics file."),
                Field::text("username", "User name").plist("SubCalAccountUsername"),
                Field::secret("password", "Password").plist("SubCalAccountPassword"),
                more::account_vpn(),
            ],
        },
        Kind {
            id: "wifi",
            category: "Network",
            group: "network",
            fixed: vec![],
            label: "Wi-Fi",
            notice: Some(
                "For networks with a shared password. For company Wi-Fi with a sign-in per user \
                 there is the kind “Wi-Fi with sign-in (802.1X)”.",
            ),
            summary: "ssid",
            payload_type: "com.apple.wifi.managed",
            fields: vec![
                Field::new(
                    "ssid",
                    "Network name (SSID)",
                    Input::Text {
                        format: Format::Plain,
                        max: 32,
                    },
                )
                .plist("SSID_STR")
                .required(),
                Field::select(
                    "encryption",
                    "Security",
                    &[
                        ("Any", "Automatic"),
                        ("WPA3", "WPA3"),
                        ("WPA2", "WPA2"),
                        ("WPA", "WPA"),
                        ("None", "Open, no password"),
                    ],
                    "Any",
                )
                .plist("EncryptionType"),
                Field::new("password", "Password", Input::Secret { min: 8, max: 64 })
                    .plist("Password")
                    .help("8 to 63 characters. Leave empty to have the device ask for it.")
                    .show_if("encryption", &["Any", "WPA3", "WPA2", "WPA"]),
                Field::bool("auto_join", "Join automatically", true).plist("AutoJoin"),
                Field::bool("hidden", "Hidden network", false).plist("HIDDEN_NETWORK"),
                Field::bool(
                    "disable_mac_randomization",
                    "Turn off private Wi-Fi address",
                    false,
                ).advanced()
                .plist("DisableAssociationMACRandomization")
                .help("Only needed if the network recognises devices by their fixed address."),
            ]
            .into_iter()
            .chain(more::wifi_proxy())
            .collect(),
        },
        Kind {
            id: "certificate",
            category: "Certificates",
            group: "certificates",
            fixed: vec![],
            label: "Certificate",
            notice: Some(
                "With a manually installed profile, a root certificate must additionally be trusted \
                 on the device: Settings, General, About, Certificate Trust Settings.",
            ),
            summary: "content",
            payload_type: "com.apple.security.pkcs1",
            fields: vec![
                Field::select(
                    "role",
                    "Kind",
                    &[
                        ("com.apple.security.root", "Root certificate (CA)"),
                        (
                            "com.apple.security.pkcs1",
                            "Intermediate or single certificate",
                        ),
                    ],
                    "com.apple.security.root",
                ),
                Field::new(
                    "content",
                    "Certificate file",
                    Input::File {
                        format: FileFormat::Certificate,
                        accept: ".cer,.crt,.pem,.der",
                        max_bytes: 64 * 1024,
                        secret: false,
                    },
                )
                .plist("PayloadContent")
                .required()
                .help("DER or PEM, without a private key."),
            ],
        },
        Kind {
            id: "identity",
            category: "Certificates",
            group: "certificates",
            fixed: vec![],
            label: "Identity (certificate with key)",
            notice: None,
            summary: "content",
            payload_type: "com.apple.security.pkcs12",
            fields: vec![
                Field::new(
                    "content",
                    "PKCS#12 file",
                    Input::File {
                        format: FileFormat::Pkcs12,
                        accept: ".p12,.pfx",
                        max_bytes: 64 * 1024,
                        secret: true,
                    },
                )
                .plist("PayloadContent")
                .required(),
                Field::secret("password", "Password of the file")
                    .plist("Password")
                    .help(PASSWORD_HELP),
            ],
        },
        Kind {
            id: "web_clip",
            category: "Device",
            group: "device",
            fixed: vec![],
            label: "Web clip",
            notice: None,
            summary: "label",
            payload_type: "com.apple.webClip.managed",
            fields: vec![
                Field::new(
                    "label",
                    "Name on the Home Screen",
                    Input::Text {
                        format: Format::Plain,
                        max: 100,
                    },
                )
                .plist("Label")
                .required(),
                Field::formatted("url", "Address", Format::Url)
                    .plist("URL")
                    .required(),
                Field::new(
                    "icon",
                    "Icon",
                    Input::File {
                        format: FileFormat::Png,
                        accept: ".png,image/png",
                        max_bytes: 256 * 1024,
                        secret: false,
                    },
                )
                .plist("Icon")
                .fetch_from("url")
                .help("PNG, ideally square. Without an icon the device shows a white tile."),
                Field::bool("removable", "May be removed on the device", true)
                    .plist("IsRemovable"),
                Field::bool("fullscreen", "Open without the browser bar", false).plist("FullScreen"),
                Field::bool("stay_fullscreen", "Open links to other websites without it as well", false)
                    .plist("IgnoreManifestScope")
                    .show_if("fullscreen", &["true"]),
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

#[derive(Clone, Debug, Serialize, PartialEq, utoipa::ToSchema)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

/// `message` is user-facing and already translated.
fn error(field: &Field, message: impl Into<String>) -> FieldError {
    FieldError {
        field: field.key.to_owned(),
        message: message.into(),
    }
}

/// Validated input of a payload.
#[derive(Debug, Default)]
pub struct Checked {
    /// Non-secret fields, as they are stored.
    pub fields: Map<String, Value>,
    /// Secrets to set.
    pub set: HashMap<String, String>,
    /// Secrets to delete.
    pub clear: Vec<String>,
}

/// Validates and cleans up the input. `secrets` holds per field the new value, `null` to delete it,
/// or nothing at all to keep the stored secret. `stored` names the secrets that already exist.
///
/// `others` lists the other payloads of the profile as (UUID, kind); references may point to those.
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
            // A hidden field has no effect; an old secret belonging to it is removed.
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
                    t("The selected payload no longer belongs to this profile."),
                )),
            },
            Input::Number { min, max } => check_number(field, given, min, max).map(|v| (v, None)),
            Input::Bool => match given {
                None => Ok((field.default.clone(), None)),
                Some(Value::Bool(b)) => Ok((Some(json!(b)), None)),
                Some(_) => Err(error(field, t("Yes or no expected."))),
            },
            Input::Select { options } => match given.or(field.default.as_ref()) {
                Some(Value::String(s)) if options.iter().any(|(value, _)| value == s) => {
                    Ok((Some(json!(s)), None))
                }
                None => Err(error(field, t("Please choose."))),
                Some(_) => Err(error(field, t("Unknown choice."))),
            },
            Input::Secret { min, max } => match secrets.get(field.key) {
                None => Ok((None, None)),
                Some(Value::Null) => Ok((None, Some(None))),
                // An empty field in the form means “do not change”.
                Some(Value::String(s)) if s.is_empty() => Ok((None, None)),
                Some(Value::String(s)) => {
                    let n = s.chars().count();
                    if n < min || n > max {
                        Err(error(
                            field,
                            tf(
                                "Between {min} and {max} characters.",
                                &[("min", &min), ("max", &max)],
                            ),
                        ))
                    } else {
                        Ok((None, Some(Some(s.clone()))))
                    }
                }
                Some(_) => Err(error(field, t("Text expected."))),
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
                // No new content: the stored one stays, along with its file name.
                None if stored.contains(field.key) => {
                    let name = given
                        .and_then(|v| v.get("name"))
                        .and_then(Value::as_str)
                        .map(clean_file_name)
                        .unwrap_or_else(|| t("file").to_owned());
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
                    errors.push(error(field, t("Required field.")));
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
        // The payload type is in the XML; it is remembered for lists and the preview.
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
                _ => Err(t("Please paste the payload again.").to_owned()),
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

/// Reads a raw payload: a single `<dict>` (or a whole plist document) with `PayloadType`.
/// The error is a user-facing message in the instance language.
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
        .map_err(|e| tf("Not valid plist XML: {error}", &[("error", &e)]))?;
    let dict = value
        .into_dictionary()
        .ok_or_else(|| t("Expected a single <dict> with the keys of the payload."))?;
    let payload_type = match dict.get("PayloadType").and_then(plist::Value::as_string) {
        Some("Configuration") => {
            return Err(
                t("This is a whole profile. Use “Import” in the profile list for that.").into(),
            );
        }
        Some(t) if !t.is_empty() => t.to_owned(),
        _ => return Err(t("The PayloadType key is missing.").into()),
    };
    Ok((payload_type, dict))
}

/// The placeholders `{{name}}` in a text, in order of appearance.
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

/// Placeholder names: lowercase letters, digits and underscore, at most 30 characters.
pub fn valid_variable(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 30
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Replaces placeholders with the values of a variant. Unknown ones are left as they are.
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
        Some(_) => return Err(error(field, t("Text expected."))),
    };
    if text.is_empty() {
        return Ok(None);
    }
    if text.len() > max {
        return Err(error(
            field,
            tf("At most {max} characters.", &[("max", &max)]),
        ));
    }
    if text.chars().any(char::is_control) {
        return Err(error(
            field,
            t("Contains control characters that are not allowed."),
        ));
    }
    // With a placeholder the final value is only known per variant.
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
            (!ok).then_some("Full address with http:// or https:// expected.")
        }
        Format::Url => url::Url::parse(text)
            .is_err()
            .then_some("Full address expected, for example https://example.org."),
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
            (!ok).then_some("Not a valid email address.")
        }
        Format::Subject => {
            let ok = text.split_once('=').is_some_and(|(name, value)| {
                let known = matches!(name, "CN" | "O" | "OU" | "L" | "ST" | "C");
                let oid = name.contains('.')
                    && name
                        .split('.')
                        .all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
                (known || oid) && !value.is_empty()
            });
            (!ok).then_some(
                "Expected CN=, O=, OU=, L=, ST=, C= or a dotted OID, followed by the value.",
            )
        }
    };
    match problem {
        Some(message) => Err(error(field, t(message))),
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
        Some(_) => return Err(error(field, t("List expected."))),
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
        return Err(error(
            field,
            tf("At most {max} entries.", &[("max", &max_items)]),
        ));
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
            tf(
                "Whole number between {min} and {max} expected.",
                &[("min", &min), ("max", &max)],
            ),
        )),
    }
}

fn clean_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base.chars().filter(|c| !c.is_control()).take(100).collect();
    if clean.trim().is_empty() {
        t("file").to_owned()
    } else {
        clean.trim().to_owned()
    }
}

/// Validates an uploaded file (`{name, data}` with Base64) and returns the name and the Base64 of the content.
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
        .ok_or_else(|| error(field, t("File is missing.")))?;
    let mut bytes = STANDARD
        .decode(data)
        .map_err(|_| error(field, t("The file could not be read.")))?;
    if bytes.len() > max_bytes {
        return Err(error(
            field,
            tf(
                "The file is larger than {size} kB.",
                &[("size", &(max_bytes / 1024))],
            ),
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
        FileFormat::Font => [&b"\x00\x01\x00\x00"[..], b"OTTO", b"true"]
            .iter()
            .any(|magic| bytes.starts_with(magic)),
    };
    if !ok {
        let expected = match format {
            FileFormat::Certificate => "Not a certificate in DER or PEM format.",
            FileFormat::Pkcs12 => "Not a PKCS#12 file.",
            FileFormat::Png => "Not a PNG image.",
            FileFormat::Font => "Not a font in TrueType or OpenType format.",
        };
        return Err(error(field, t(expected)));
    }
    Ok((clean_file_name(name), STANDARD.encode(bytes)))
}

/// Extracts the first certificate from a PEM file.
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

    /// Most checks need no references to other payloads.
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
    fn kinds_are_consistent() {
        let mut ids = HashSet::new();
        for kind in kinds() {
            assert!(ids.insert(kind.id), "duplicate kind {}", kind.id);
            let mut keys = HashSet::new();
            for (i, field) in kind.fields.iter().enumerate() {
                assert!(
                    keys.insert(field.key),
                    "{}: duplicate field {}",
                    kind.id,
                    field.key
                );
                // Whoever leaves “Advanced” closed must neither miss a required field nor the switch for a visible one.
                let parent = field
                    .show_if
                    .and_then(|(other, _)| kind.fields.iter().find(|f| f.key == other));
                let parent_advanced = parent.is_some_and(|f| f.advanced);
                assert!(
                    if field.advanced {
                        !field.required || parent_advanced || field.default.is_some()
                    } else {
                        !parent_advanced
                    },
                    "{}: {} must not depend on “Advanced”",
                    kind.id,
                    field.key
                );
                if let Some((other, _)) = field.show_if {
                    // The condition must point to an earlier field, otherwise it is still unknown during validation.
                    assert!(
                        kind.fields[..i].iter().any(|f| f.key == other),
                        "{}: {} depends on a later field",
                        kind.id,
                        field.key
                    );
                }
            }
            for field in &kind.fields {
                assert!(
                    field.fetch_from.is_none_or(|from| keys.contains(from)),
                    "{}: {} is fetched from a missing field",
                    kind.id,
                    field.key
                );
            }
            assert!(
                keys.contains(kind.summary),
                "{}: summary field is missing",
                kind.id
            );
            let mut paths = HashSet::new();
            for field in &kind.fields {
                if let Some(path) = field.plist {
                    assert!(paths.insert(path), "{}: duplicate key {path}", kind.id);
                }
                if let Input::Ref { kinds } = field.input {
                    for target in kinds {
                        assert!(
                            super::kind(target).is_some(),
                            "{}: kind {target} is missing",
                            kind.id
                        );
                    }
                }
            }
            for (path, _) in &kind.fixed {
                assert!(
                    paths.insert(path),
                    "{}: duplicate fixed key {path}",
                    kind.id
                );
            }
            let group = match kind.category {
                "Accounts" => "accounts",
                "Network" => "network",
                "Certificates" => "certificates",
                "Device" => "device",
                "Other" => "other",
                other => panic!("{}: unknown category {other}", kind.id),
            };
            assert_eq!(kind.group, group, "{}: group and category differ", kind.id);
        }
    }

    #[test]
    fn lists_and_references() {
        let dns = kind("dns").unwrap();
        let ok = check(
            dns,
            &obj(json!({ "name": "DNS", "protocol": "TLS", "server_name": "dns.example.org", "server_url": "has no effect",
                         "addresses": " 192.0.2.1 \n\n192.0.2.1\n2001:db8::1 ", "match_domains": [] })),
            &Map::new(),
            &HashSet::new(),
        )
        .unwrap();
        // Text with lines becomes a list, without empty lines and duplicates; an empty list is dropped.
        assert_eq!(ok.fields["addresses"], json!(["192.0.2.1", "2001:db8::1"]));
        assert!(!ok.fields.contains_key("match_domains"));
        assert!(!ok.fields.contains_key("server_url"));
        let bad = check(
            dns,
            &obj(json!({ "name": "DNS", "protocol": "TLS", "addresses": ["not a host!"] })),
            &Map::new(),
            &HashSet::new(),
        )
        .unwrap_err();
        assert_eq!(fields_of(bad), ["server_name", "addresses"]);

        let vpn = kind("vpn_ikev2").unwrap();
        let base = json!({ "name": "Office", "server": "vpn.example.org", "remote_id": "vpn.example.org",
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
        // A reference to the wrong kind or to nothing does not count; as a required field it is then missing.
        let mut wrong = obj(base);
        wrong.insert("identity".into(), json!("U-2"));
        let errors = super::check(vpn, &wrong, &Map::new(), &HashSet::new(), &others).unwrap_err();
        assert_eq!(fields_of(errors), ["identity"]);
        wrong.remove("identity");
        let errors = super::check(vpn, &wrong, &Map::new(), &HashSet::new(), &others).unwrap_err();
        assert_eq!(fields_of(errors), ["identity"]);
    }

    #[test]
    fn mail_required_fields_and_defaults() {
        let kind = kind("mail").unwrap();
        let errors = check(kind, &Map::new(), &Map::new(), &HashSet::new()).unwrap_err();
        assert_eq!(fields_of(errors), ["in_host", "out_host"]);

        let ok = check(
            kind,
            &obj(json!({ "in_host": " imap.example.org ", "out_host": "smtp.example.org", "unknown": 1 })),
            &obj(json!({ "in_password": "secret", "out_password": "has no effect" })),
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(ok.fields["in_host"], "imap.example.org");
        // The default of a port only prefills the form; without a value the device's default applies.
        assert!(!ok.fields.contains_key("in_port"));
        assert_eq!(ok.fields["out_same_password"], true);
        assert_eq!(ok.fields["account_type"], "EmailTypeIMAP");
        assert!(!ok.fields.contains_key("unknown"));
        // The outgoing password is hidden as long as the incoming password is used for both.
        assert_eq!(ok.set.keys().collect::<Vec<_>>(), ["in_password"]);
    }

    #[test]
    fn formats_are_validated() {
        let kind = kind("mail").unwrap();
        let errors = check(
            kind,
            &obj(json!({
                "in_host": "https://imap.example.org/", "out_host": "smtp.example.org",
                "email": "no-at", "in_port": 70000, "account_type": "EmailTypeFax", "in_ssl": "yes"
            })),
            &Map::new(),
            &HashSet::new(),
        )
        .unwrap_err();
        assert_eq!(
            fields_of(errors),
            ["email", "account_type", "in_host", "in_port", "in_ssl"]
        );

        let subscription = super::kind("subscribed_calendar").unwrap();
        assert!(
            check(
                subscription,
                &obj(json!({ "url": "webcal.example.org/a.ics" })),
                &Map::new(),
                &HashSet::new()
            )
            .is_err()
        );
        assert!(
            check(
                subscription,
                &obj(json!({ "url": "https://example.org/a.ics" })),
                &Map::new(),
                &HashSet::new()
            )
            .is_ok()
        );
    }

    #[test]
    fn secret_keep_set_delete() {
        let kind = kind("caldav").unwrap();
        let fields = obj(json!({ "host": "dav.example.org" }));
        let stored = HashSet::from(["password".to_owned()]);

        let keep = check(kind, &fields, &Map::new(), &stored).unwrap();
        assert!(keep.set.is_empty() && keep.clear.is_empty());
        let empty = check(kind, &fields, &obj(json!({ "password": "" })), &stored).unwrap();
        assert!(empty.set.is_empty() && empty.clear.is_empty());
        let set = check(kind, &fields, &obj(json!({ "password": "new" })), &stored).unwrap();
        assert_eq!(set.set["password"], "new");
        let clear = check(kind, &fields, &obj(json!({ "password": null })), &stored).unwrap();
        assert_eq!(clear.clear, ["password"]);
        // A secret never ends up in the ordinary fields, even when it is sent there.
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
    fn wifi_password_only_with_encryption() {
        let kind = kind("wifi").unwrap();
        let short = check(
            kind,
            &obj(json!({ "ssid": "Home" })),
            &obj(json!({ "password": "short" })),
            &HashSet::new(),
        );
        assert_eq!(fields_of(short.unwrap_err()), ["password"]);

        let stored = HashSet::from(["password".to_owned()]);
        let open = check(
            kind,
            &obj(json!({ "ssid": "Guest", "encryption": "None" })),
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
    fn certificate_pem_becomes_der() {
        let kind = kind("certificate").unwrap();
        let der = [0x30u8, 0x03, 0x02, 0x01, 0x01];
        let pem = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            STANDARD.encode(der)
        );
        let file = json!({ "name": "C:\\path\\ca.pem", "data": STANDARD.encode(pem) });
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

        let junk = json!({ "name": "x.cer", "data": STANDARD.encode("not a certificate") });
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
    fn identity_content_is_secret() {
        let kind = kind("identity").unwrap();
        let file = json!({ "name": "me.p12", "data": STANDARD.encode([0x30u8, 0x00]) });
        let ok = check(
            kind,
            &Map::new(),
            &obj(json!({ "content": file })),
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(ok.fields["content"], json!({ "name": "me.p12" }));
        assert!(ok.set.contains_key("content"));

        // On the next save without a new file the content stays, and it is still required.
        let stored = HashSet::from(["content".to_owned()]);
        let again = check(
            kind,
            &obj(json!({ "content": { "name": "me.p12" } })),
            &Map::new(),
            &stored,
        )
        .unwrap();
        assert!(again.set.is_empty());
        assert_eq!(again.fields["content"]["name"], "me.p12");
        assert!(check(kind, &Map::new(), &obj(json!({ "content": null })), &stored).is_err());
    }
}
