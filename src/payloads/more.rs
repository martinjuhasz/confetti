//! Further kinds that iOS accepts without MDM and without supervision (schema as of December 2026).

use serde_json::json;

use super::{Encode, Field, FileFormat, Format, HOST_HELP, Input, Kind, PASSWORD_HELP};

const IDENTITY: &[&str] = &["identity"];
const CERTIFICATE: &[&str] = &["certificate"];
const IDENTITY_HELP: &str =
    "An “Identity” payload of this profile. Add it there first, then select it here.";
const ON_DEMAND_HELP: &str = "The device connects on its own as soon as it is online.";

fn on_demand() -> Field {
    Field::bool("on_demand", "Connect automatically", false).help(ON_DEMAND_HELP)
}

fn on_demand_exclude_ssids() -> Field {
    Field::list(
        "on_demand_exclude_ssids",
        "Except in these Wi-Fi networks",
        Format::Plain,
    )
    .help("One SSID per line. The connection stays off in these networks, for example at home.")
    .show_if("on_demand", &["true"])
}

fn restriction(key: &'static str, label: &'static str) -> Field {
    Field::bool(key, label, true).plist(key)
}

fn force(key: &'static str, label: &'static str) -> Field {
    Field::bool(key, label, false).plist(key)
}

pub(super) fn kinds() -> Vec<Kind> {
    vec![
        Kind {
            id: "exchange",
            label: "Exchange account",
            category: "Accounts",
            group: "accounts",
            notice: None,
            summary: "host",
            payload_type: "com.apple.eas.account",
            fixed: vec![],
            fields: vec![
                Field::formatted("email", "Email address", Format::Email)
                    .plist("EmailAddress")
                    .help("Leave empty to have the device ask for it during setup."),
                Field::formatted("host", "Server", Format::Host)
                    .plist("Host")
                    .required()
                    .help(HOST_HELP),
                Field::bool("ssl", "Encrypted connection (TLS)", true).plist("SSL"),
                Field::text("username", "User name").plist("UserName"),
                Field::bool("oauth", "Sign in with OAuth (no stored password)", false)
                    .plist("OAuth"),
                Field::secret("password", "Password")
                    .plist("Password")
                    .help(PASSWORD_HELP)
                    .show_if("oauth", &["false"]),
                Field::select(
                    "past_days",
                    "Sync mail from the past",
                    &[
                        ("1", "1 day"),
                        ("3", "3 days"),
                        ("7", "1 week"),
                        ("14", "2 weeks"),
                        ("31", "1 month"),
                        ("0", "All"),
                    ],
                    "7",
                )
                .plist("MailNumberOfPastDaysToSync")
                .encode(Encode::Int),
                Field::bool("mail", "Mail", true).plist("EnableMail").group("Services"),
                Field::bool("contacts", "Contacts", true).plist("EnableContacts"),
                Field::bool("calendars", "Calendars", true).plist("EnableCalendars"),
                Field::bool("reminders", "Reminders", true).plist("EnableReminders"),
                Field::bool("notes", "Notes", true).plist("EnableNotes"),
                Field::bool(
                    "prevent_move",
                    "Do not allow moving mail to other accounts",
                    false,
                )
                .plist("PreventMove")
                .group("Rules"),
                Field::bool("mail_drop", "Allow Mail Drop", false).plist("allowMailDrop"),
            ],
        },
        Kind {
            id: "ldap",
            label: "Directory (LDAP)",
            category: "Accounts",
            group: "accounts",
            notice: None,
            summary: "description",
            payload_type: "com.apple.ldap.account",
            fixed: vec![],
            fields: vec![
                Field::text("description", "Label").plist("LDAPAccountDescription"),
                Field::formatted("host", "Server", Format::Host)
                    .plist("LDAPAccountHostName")
                    .required()
                    .help(HOST_HELP),
                Field::bool("ssl", "Encrypted connection (TLS)", true)
                    .plist("LDAPAccountUseSSL"),
                Field::text("username", "User name").plist("LDAPAccountUserName"),
                Field::secret("password", "Password")
                    .plist("LDAPAccountPassword")
                    .help(PASSWORD_HELP),
                Field::text("search_base", "Search base")
                    .plist("LDAPSearchSettings.0.LDAPSearchSettingSearchBase")
                    .help("For example ou=people,dc=example,dc=org.")
                    .group("Search"),
                Field::select(
                    "search_scope",
                    "Search scope",
                    &[
                        ("LDAPSearchSettingScopeSubtree", "All levels below"),
                        ("LDAPSearchSettingScopeOneLevel", "Only the next level"),
                        ("LDAPSearchSettingScopeBase", "Only the search base itself"),
                    ],
                    "LDAPSearchSettingScopeSubtree",
                )
                .plist("LDAPSearchSettings.0.LDAPSearchSettingScope"),
            ],
        },
        Kind {
            id: "google",
            label: "Google account",
            category: "Accounts",
            group: "accounts",
            notice: Some(
                "Only adds the account. The password is entered at Google during setup on the device.",
            ),
            summary: "email",
            payload_type: "com.apple.google-oauth",
            fixed: vec![],
            fields: vec![
                Field::formatted("email", "Email address", Format::Email)
                    .plist("EmailAddress")
                    .required(),
                Field::text("description", "Label").plist("AccountDescription"),
                Field::text("name", "Display name").plist("AccountName"),
            ],
        },
        Kind {
            id: "wifi_enterprise",
            label: "Wi-Fi with sign-in (802.1X)",
            category: "Network",
            group: "network",
            notice: Some(
                "For networks where everyone signs in with their own user name or certificate. \
                 Without details about the server certificate, the device asks on first connection whether to trust the server.",
            ),
            summary: "ssid",
            payload_type: "com.apple.wifi.managed",
            fixed: vec![],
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
                    &[("Any", "Automatic"), ("WPA3", "WPA3"), ("WPA2", "WPA2")],
                    "Any",
                )
                .plist("EncryptionType"),
                Field::bool("auto_join", "Connect automatically", true).plist("AutoJoin"),
                Field::bool("hidden", "Hidden network", false).plist("HIDDEN_NETWORK"),
                Field::select(
                    "eap_type",
                    "Protocol",
                    &[
                        ("25", "PEAP"),
                        ("21", "TTLS"),
                        ("13", "TLS (certificate)"),
                        ("43", "EAP-FAST"),
                    ],
                    "25",
                )
                .plist("EAPClientConfiguration.AcceptEAPTypes")
                .encode(Encode::IntArray)
                .group("Sign-in"),
                Field::select(
                    "inner",
                    "Inner authentication",
                    &[
                        ("MSCHAPv2", "MSCHAPv2"),
                        ("PAP", "PAP"),
                        ("CHAP", "CHAP"),
                        ("MSCHAP", "MSCHAP"),
                        ("EAP", "EAP"),
                    ],
                    "MSCHAPv2",
                )
                .plist("EAPClientConfiguration.TTLSInnerAuthentication")
                .show_if("eap_type", &["21"]),
                Field::text("username", "User name")
                    .plist("EAPClientConfiguration.UserName")
                    .show_if("eap_type", &["25", "21", "43"]),
                Field::secret("password", "Password")
                    .plist("EAPClientConfiguration.UserPassword")
                    .help(PASSWORD_HELP)
                    .show_if("eap_type", &["25", "21", "43"]),
                Field::text("outer_identity", "Outer identity")
                    .plist("EAPClientConfiguration.OuterIdentity")
                    .help("Usually “anonymous”. Hides the user name from the wireless network.")
                    .show_if("eap_type", &["25", "21", "43"]),
                Field::reference("identity", "Client certificate", IDENTITY)
                    .plist("PayloadCertificateUUID")
                    .help(IDENTITY_HELP),
                Field::reference("anchor", "Certificate of the server or its CA", CERTIFICATE)
                    .plist("EAPClientConfiguration.PayloadCertificateAnchorUUID")
                    .encode(Encode::Array)
                    .help("A “Certificate” payload of this profile.")
                    .group("Server verification"),
                Field::list("server_names", "Trusted server names", Format::Plain)
                    .plist("EAPClientConfiguration.TLSTrustedServerNames")
                    .help("One per line, as written in the server certificate; * is allowed."),
            ],
        },
        Kind {
            id: "vpn_ikev2",
            label: "VPN (IKEv2)",
            category: "Network",
            group: "network",
            notice: None,
            summary: "name",
            payload_type: "com.apple.vpn.managed",
            fixed: vec![("VPNType", json!("IKEv2"))],
            fields: vec![
                Field::text("name", "Connection name")
                    .plist("UserDefinedName")
                    .required(),
                Field::formatted("server", "Server", Format::Host)
                    .plist("IKEv2.RemoteAddress")
                    .required()
                    .help(HOST_HELP),
                Field::text("remote_id", "Remote identifier")
                    .plist("IKEv2.RemoteIdentifier")
                    .required()
                    .help("Usually the server name."),
                Field::text("local_id", "Local identifier")
                    .plist("IKEv2.LocalIdentifier")
                    .required()
                    .help("Usually the user name or the name in the client certificate."),
                Field::select(
                    "auth",
                    "Sign-in",
                    &[
                        ("None", "User name and password (EAP)"),
                        ("SharedSecret", "Shared secret"),
                        ("Certificate", "Certificate"),
                    ],
                    "None",
                )
                .plist("IKEv2.AuthenticationMethod")
                .group("Sign-in"),
                Field::text("username", "User name")
                    .plist("IKEv2.AuthName")
                    .show_if("auth", &["None"]),
                Field::secret("password", "Password")
                    .plist("IKEv2.AuthPassword")
                    .help(PASSWORD_HELP)
                    .show_if("auth", &["None"]),
                Field::secret("shared_secret", "Shared secret")
                    .plist("IKEv2.SharedSecret")
                    .required()
                    .show_if("auth", &["SharedSecret"]),
                Field::reference("identity", "Client certificate", IDENTITY)
                    .plist("IKEv2.PayloadCertificateUUID")
                    .required()
                    .help(IDENTITY_HELP)
                    .show_if("auth", &["Certificate"]),
                Field::text("server_ca", "Name of the server CA")
                    .plist("IKEv2.ServerCertificateIssuerCommonName")
                    .help("Common name of the issuer. Needed when the server presents a certificate the device does not trust anyway.")
                    .group("Connection"),
                on_demand(),
                on_demand_exclude_ssids(),
                Field::flag("all_traffic", "Send all traffic through the VPN", false)
                    .plist("IKEv2.IncludeAllNetworks"),
                Field::flag("pfs", "Perfect Forward Secrecy", false).plist("IKEv2.EnablePFS"),
            ],
        },
        Kind {
            id: "vpn_ipsec",
            label: "VPN (IPsec, Cisco)",
            category: "Network",
            group: "network",
            notice: None,
            summary: "name",
            payload_type: "com.apple.vpn.managed",
            fixed: vec![("VPNType", json!("IPSec")), ("IPSec.XAuthEnabled", json!(1))],
            fields: vec![
                Field::text("name", "Connection name")
                    .plist("UserDefinedName")
                    .required(),
                Field::formatted("server", "Server", Format::Host)
                    .plist("IPSec.RemoteAddress")
                    .required()
                    .help(HOST_HELP),
                Field::select(
                    "auth",
                    "Device sign-in",
                    &[
                        ("SharedSecret", "Group name and shared secret"),
                        ("Certificate", "Certificate"),
                    ],
                    "SharedSecret",
                )
                .plist("IPSec.AuthenticationMethod"),
                Field::text("group", "Group name")
                    .plist("IPSec.LocalIdentifier")
                    .show_if("auth", &["SharedSecret"]),
                Field::secret("shared_secret", "Shared secret")
                    .plist("IPSec.SharedSecret")
                    .encode(Encode::Data)
                    .show_if("auth", &["SharedSecret"]),
                Field::reference("identity", "Client certificate", IDENTITY)
                    .plist("IPSec.PayloadCertificateUUID")
                    .required()
                    .help(IDENTITY_HELP)
                    .show_if("auth", &["Certificate"]),
                Field::text("username", "User name").plist("IPSec.XAuthName"),
                Field::secret("password", "Password")
                    .plist("IPSec.XAuthPassword")
                    .help(PASSWORD_HELP),
            ],
        },
        Kind {
            id: "vpn_l2tp",
            label: "VPN (L2TP)",
            category: "Network",
            group: "network",
            notice: None,
            summary: "name",
            payload_type: "com.apple.vpn.managed",
            fixed: vec![
                ("VPNType", json!("L2TP")),
                ("IPSec.AuthenticationMethod", json!("SharedSecret")),
            ],
            fields: vec![
                Field::text("name", "Connection name")
                    .plist("UserDefinedName")
                    .required(),
                Field::formatted("server", "Server", Format::Host)
                    .plist("PPP.CommRemoteAddress")
                    .required()
                    .help(HOST_HELP),
                Field::text("username", "User name").plist("PPP.AuthName"),
                Field::secret("password", "Password")
                    .plist("PPP.AuthPassword")
                    .help(PASSWORD_HELP),
                Field::secret("shared_secret", "Shared secret")
                    .plist("IPSec.SharedSecret")
                    .encode(Encode::Data),
                Field::flag("all_traffic", "Send all traffic through the VPN", true)
                    .plist("IPv4.OverridePrimary"),
            ],
        },
        Kind {
            id: "wireguard",
            label: "VPN (WireGuard)",
            category: "Network",
            group: "network",
            notice: Some(
                "Needs the “WireGuard” app from the App Store on the device. Without the app the connection has no effect.",
            ),
            summary: "name",
            payload_type: "com.apple.vpn.managed",
            fixed: vec![
                ("VPNType", json!("VPN")),
                ("VPNSubType", json!("com.wireguard.ios")),
                ("VPN.AuthenticationMethod", json!("Password")),
                (
                    "VPN.ProviderBundleIdentifier",
                    json!("com.wireguard.ios.network-extension"),
                ),
            ],
            fields: vec![
                Field::text("name", "Connection name")
                    .plist("UserDefinedName")
                    .required(),
                Field::formatted("server", "Server", Format::Host)
                    .plist("VPN.RemoteAddress")
                    .required()
                    .help("Only displayed, for example vpn.example.org:51820. The configuration is what counts."),
                Field::new("config", "Configuration", Input::Secret { min: 20, max: 8000 })
                    .plist("VendorConfig.WgQuickConfig")
                    .required()
                    .multiline()
                    .help("Contents of the .conf file (wg-quick), with [Interface] and [Peer]. Contains the private key and is stored encrypted."),
                on_demand(),
                on_demand_exclude_ssids(),
            ],
        },
        Kind {
            id: "dns",
            label: "Encrypted DNS",
            category: "Network",
            group: "network",
            notice: Some(
                "Applies to the whole device unless a VPN sets its own DNS servers. \
                 Apple marked this kind as deprecated with iOS 27; it still works.",
            ),
            summary: "protocol",
            payload_type: "com.apple.dnsSettings.managed",
            fixed: vec![],
            fields: vec![
                Field::select(
                    "protocol",
                    "Protocol",
                    &[("HTTPS", "DNS over HTTPS"), ("TLS", "DNS over TLS")],
                    "HTTPS",
                )
                .plist("DNSSettings.DNSProtocol"),
                Field::formatted("server_url", "Server address", Format::HttpUrl)
                    .plist("DNSSettings.ServerURL")
                    .required()
                    .help("For example https://dns.example.org/dns-query.")
                    .show_if("protocol", &["HTTPS"]),
                Field::formatted("server_name", "Server name", Format::Host)
                    .plist("DNSSettings.ServerName")
                    .required()
                    .help(HOST_HELP)
                    .show_if("protocol", &["TLS"]),
                Field::list("addresses", "Server IP addresses", Format::Host)
                    .plist("DNSSettings.ServerAddresses")
                    .help("One per line. Only needed if the server name cannot be resolved otherwise."),
                Field::list("match_domains", "Only for these domains", Format::Host)
                    .plist("DNSSettings.SupplementalMatchDomains")
                    .help("One per line. Leave empty to use the server for all queries."),
            ],
        },
        Kind {
            id: "apn",
            label: "Cellular (APN)",
            category: "Network",
            group: "network",
            notice: Some(
                "Replaces the carrier’s access point for cellular data. With wrong values \
                 the device can no longer go online on the move until the profile is removed.",
            ),
            summary: "name",
            payload_type: "com.apple.cellular",
            fixed: vec![],
            fields: vec![
                Field::text("name", "Access point (APN)")
                    .plist("APNs.0.Name")
                    .required(),
                Field::select(
                    "auth",
                    "Sign-in",
                    &[("PAP", "PAP"), ("CHAP", "CHAP")],
                    "PAP",
                )
                .plist("APNs.0.AuthenticationType"),
                Field::text("username", "User name").plist("APNs.0.Username"),
                Field::secret("password", "Password").plist("APNs.0.Password"),
                Field::formatted("proxy", "Proxy server", Format::Host).plist("APNs.0.ProxyServer"),
                Field::port("proxy_port", "Proxy port").plist("APNs.0.ProxyPort"),
            ],
        },
        Kind {
            id: "passcode",
            label: "Passcode policy",
            category: "Device",
            group: "device",
            notice: Some(
                "If the current passcode does not meet the rules, the device asks for a new one after installation. \
                 Apple marked this kind as deprecated with iOS 27; it still works.",
            ),
            summary: "force",
            payload_type: "com.apple.mobiledevice.passwordpolicy",
            fixed: vec![],
            fields: vec![
                Field::bool("force", "Require passcode", true).plist("forcePIN"),
                Field::bool("simple", "Allow simple passcodes (1234, 1111)", true)
                    .plist("allowSimple"),
                Field::bool("alphanumeric", "Require letters and digits", false)
                    .plist("requireAlphanumeric"),
                Field::number("min_length", "Minimum length", 0, 16).plist("minLength"),
                Field::number("min_complex", "Minimum number of special characters", 0, 4)
                    .plist("minComplexChars"),
                Field::number("max_inactivity", "Auto-lock after at most (minutes)", 0, 15)
                    .plist("maxInactivity")
                    .group("Lock"),
                Field::number("grace", "Unlock without passcode for at most (minutes)", 0, 240)
                    .plist("maxGracePeriod"),
                Field::number("max_failed", "Failed attempts before the device is erased", 2, 11)
                    .plist("maxFailedAttempts")
                    .help("Leave empty so that nothing is erased."),
                Field::number("max_age", "Change passcode after (days)", 1, 730)
                    .plist("maxPINAgeInDays")
                    .group("Rotation"),
                Field::number("history", "Do not reuse recent passcodes (count)", 1, 50)
                    .plist("pinHistory"),
            ],
        },
        Kind {
            id: "restrictions",
            label: "Restrictions",
            category: "Device",
            group: "device",
            notice: Some(
                "Only the part that also applies without supervision. A cleared checkbox blocks the feature \
                 for as long as the profile is installed.",
            ),
            summary: "allowCamera",
            payload_type: "com.apple.applicationaccess",
            fixed: vec![],
            fields: vec![
                restriction("allowCamera", "Allow use of camera").group("Device"),
                restriction("allowScreenShot", "Allow screenshots and screen recording"),
                restriction("allowFingerprintForUnlock", "Allow Face ID or Touch ID to unlock device"),
                restriction("allowAutoUnlock", "Allow auto unlock with Apple Watch"),
                restriction("allowActivityContinuation", "Allow Handoff"),
                restriction("allowInAppPurchases", "Allow in-app purchases"),
                restriction("allowEnterpriseAppTrust", "Allow trusting new enterprise app authors"),
                restriction("allowUntrustedTLSPrompt", "Allow users to accept untrusted TLS certificates")
                    .help("When cleared, the device rejects such connections without asking."),
                restriction("allowLockScreenControlCenter", "Show Control Center in Lock Screen").group("Lock Screen"),
                restriction("allowLockScreenNotificationsView", "Show Notification Center in Lock Screen"),
                restriction("allowLockScreenTodayView", "Show Today view in Lock Screen"),
                restriction("allowPassbookWhileLocked", "Allow Wallet while locked"),
                restriction("allowCloudBackup", "Allow iCloud Backup").group("iCloud"),
                restriction("allowCloudKeychainSync", "Allow iCloud Keychain"),
                restriction("allowCloudPhotoLibrary", "Allow iCloud Photos"),
                restriction("allowSharedStream", "Allow Shared Albums"),
                restriction("allowDiagnosticSubmission", "Allow sending diagnostic and usage data to Apple").group("Privacy"),
                restriction("allowApplePersonalizedAdvertising", "Allow personalized ads delivered by Apple"),
                restriction("allowSpotlightInternetResults", "Allow Siri Suggestions from the internet"),
                restriction("allowGlobalBackgroundFetchWhenRoaming", "Allow automatic sync while roaming"),
                force("forceLimitAdTracking", "Force limited ad tracking"),
                force("forceEncryptedBackup", "Force encrypted backups"),
                force("forceWatchWristDetection", "Force Apple Watch wrist detection"),
                force("forceAirPlayOutgoingRequestsPairingPassword", "Require pairing password for outgoing AirPlay requests"),
                restriction("safariAllowJavaScript", "Enable JavaScript").group("Safari"),
                restriction("safariAllowPopups", "Allow pop-ups"),
                force("safariForceFraudWarning", "Force fraud warning"),
                Field::select(
                    "ratingApps",
                    "Allowed app ratings up to",
                    &[
                        ("1000", "All"),
                        ("600", "17+"),
                        ("300", "12+"),
                        ("200", "9+"),
                        ("100", "4+"),
                        ("0", "Don’t allow apps"),
                    ],
                    "1000",
                )
                .plist("ratingApps")
                .encode(Encode::Int)
                .group("Media content"),
                restriction("allowBookstoreErotica", "Allow explicit sexual content in Apple Books"),
            ],
        },
        Kind {
            id: "font",
            label: "Font",
            category: "Device",
            group: "device",
            notice: None,
            summary: "font",
            payload_type: "com.apple.font",
            fixed: vec![],
            fields: vec![
                Field::new(
                    "font",
                    "Font file",
                    Input::File {
                        format: FileFormat::Font,
                        accept: ".ttf,.otf,.ttc",
                        max_bytes: 1024 * 1024,
                        secret: false,
                    },
                )
                .plist("Font")
                .required()
                .help("TrueType or OpenType, at most 1 MB. One payload per font style."),
            ],
        },
        Kind {
            id: "airprint",
            label: "Printer (AirPrint)",
            category: "Device",
            group: "device",
            notice: Some("For printers the device does not find on the network by itself."),
            summary: "host",
            payload_type: "com.apple.airprint",
            fixed: vec![],
            fields: vec![
                Field::formatted("host", "Printer address", Format::Host)
                    .plist("AirPrint.0.IPAddress")
                    .required()
                    .help("IP address or name, without ipp://."),
                Field::text("path", "Path")
                    .plist("AirPrint.0.ResourcePath")
                    .required()
                    .default(json!("/ipp/print"))
                    .help("Found in the printer’s network details, often /ipp/print."),
                Field::number("port", "Port", 0, 65535)
                    .plist("AirPrint.0.Port")
                    .help("Leave empty for the default port."),
                Field::bool("tls", "Encrypted connection (TLS)", false)
                    .plist("AirPrint.0.ForceTLS"),
            ],
        },
        Kind {
            id: "raw",
            label: "Custom payload (XML)",
            category: "Other",
            group: "other",
            notice: Some(
                "For kinds without a form of their own. conf:etti only checks that the XML can be read, not that the device accepts it. \
                 conf:etti sets PayloadIdentifier and PayloadUUID itself so that a new version replaces the old one.",
            ),
            summary: "name",
            payload_type: "",
            fixed: vec![],
            fields: vec![
                Field::text("name", "Label")
                    .required()
                    .help("Only shown in the list of payloads."),
                Field::new(
                    "xml",
                    "Content",
                    Input::Secret {
                        min: 20,
                        max: 200_000,
                    },
                )
                .required()
                .multiline()
                .help("A single <dict>…</dict> with PayloadType and the keys of the kind. May contain passwords and is therefore stored encrypted; paste it again to change it."),
            ],
        },
    ]
}
