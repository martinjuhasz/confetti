//! Further kinds that iOS 27 accepts without MDM and without supervision (schema as of December 2026).
//! Nothing that Apple marks as deprecated or announces to require supervision belongs here.

use serde_json::json;

use super::{Encode, Field, FileFormat, Format, HOST_HELP, Input, Kind, PASSWORD_HELP};

/// Kinds that put a certificate with its key on the device.
const IDENTITY: &[&str] = &["identity", "scep", "acme"];
const CERTIFICATE: &[&str] = &["certificate"];
const IDENTITY_HELP: &str =
    "An “Identity”, SCEP or ACME payload of this profile. Add it there first, then select it here.";
const ON_DEMAND_HELP: &str = "The device connects on its own as soon as it is online.";

/// When the device connects by itself. `render` turns the fields into rules, `import` reads them back.
fn on_demand() -> Vec<Field> {
    vec![
        Field::bool("on_demand", "Connect automatically", false).help(ON_DEMAND_HELP),
        Field::select(
            "on_demand_network",
            "Connect automatically in",
            &[
                ("Any", "All networks"),
                ("Cellular", "Cellular only"),
                ("WiFi", "Wi-Fi only"),
            ],
            "Any",
        )
        .show_if("on_demand", &["true"]),
        Field::list(
            "on_demand_exclude_ssids",
            "Except in these Wi-Fi networks",
            Format::Plain,
        )
        .help("One SSID per line. The connection stays off in these networks, for example at home.")
        .show_if("on_demand", &["true"]),
        Field::list("on_demand_domains", "Connect only for these domains", Format::Host).advanced()
            .help("One per line. The device then connects when one of them is opened but cannot be found without the VPN. Leave empty to connect at once.")
            .show_if("on_demand", &["true"]),
        Field::formatted("on_demand_probe", "Test address for these domains", Format::HttpUrl).advanced()
            .help("For domains that can also be found without the VPN: the device connects if this address does not answer.")
            .show_if("on_demand", &["true"]),
    ]
}

/// The connection itself, the same for the whole device and for single domains.
fn ikev2() -> Vec<Field> {
    vec![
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
                Field::text("server_ca", "Name of the server CA").advanced()
                    .plist("IKEv2.ServerCertificateIssuerCommonName")
                    .help("Common name of the issuer. Needed when the server presents a certificate the device does not trust anyway.")
                    .group("Connection"),
        Field::flag("pfs", "Perfect Forward Secrecy", false).advanced().plist("IKEv2.EnablePFS"),
    ]
}

/// Lets an account use a VPN for single domains.
pub(super) fn account_vpn() -> Field {
    Field::reference("vpn", "Connect through a VPN", &["vpn_domains"])
        .advanced()
        .plist("VPNUUID")
        .help("A payload “VPN for single domains and accounts” of this profile.")
        .group("Connection")
}

fn restriction(key: &'static str, label: &'static str) -> Field {
    Field::bool(key, label, true).plist(key)
}

fn force(key: &'static str, label: &'static str) -> Field {
    Field::bool(key, label, false).plist(key)
}

/// Proxy of a Wi-Fi network, the same for both Wi-Fi kinds.
pub(super) fn wifi_proxy() -> Vec<Field> {
    vec![
        Field::select(
            "proxy",
            "Proxy",
            &[
                ("None", "None"),
                ("Manual", "Manual"),
                ("Auto", "Automatic (PAC file)"),
            ],
            "None",
        )
        .advanced()
        .plist("ProxyType")
        .group("Proxy"),
        Field::formatted("proxy_server", "Proxy server", Format::Host)
            .advanced()
            .plist("ProxyServer")
            .required()
            .help(HOST_HELP)
            .show_if("proxy", &["Manual"]),
        Field::port("proxy_port", "Proxy port")
            .advanced()
            .plist("ProxyServerPort")
            .required()
            .show_if("proxy", &["Manual"]),
        Field::text("proxy_username", "User name")
            .advanced()
            .plist("ProxyUsername")
            .show_if("proxy", &["Manual"]),
        Field::secret("proxy_password", "Password")
            .advanced()
            .plist("ProxyPassword")
            .show_if("proxy", &["Manual"]),
        Field::formatted("proxy_pac_url", "Address of the PAC file", Format::HttpUrl)
            .advanced()
            .plist("ProxyPACURL")
            .help("Leave empty to have the device look for it in the network.")
            .show_if("proxy", &["Auto"]),
        Field::bool(
            "proxy_pac_fallback",
            "Connect directly if the PAC file cannot be reached",
            false,
        )
        .advanced()
        .plist("ProxyPACFallbackAllowed")
        .show_if("proxy", &["Auto"]),
    ]
}

pub(super) fn prevent_app_sheet() -> Field {
    Field::bool(
        "prevent_app_sheet",
        "Send only from the Mail app, not from other apps",
        false,
    )
    .advanced()
    .plist("PreventAppSheet")
}

pub(super) fn exclude_recents() -> Field {
    Field::bool("exclude_recents", "Do not sync recent addresses", false)
        .advanced()
        .plist("disableMailRecentsSyncing")
}

/// S/MIME, the same for mail and Exchange accounts.
pub(super) fn smime() -> Vec<Field> {
    vec![
        Field::bool("smime_sign", "Sign outgoing mail", false).advanced()
            .plist("SMIMESigningEnabled")
            .group("S/MIME"),
        Field::reference("smime_sign_identity", "Certificate for signing", IDENTITY).advanced()
            .plist("SMIMESigningCertificateUUID")
            .required()
            .help(IDENTITY_HELP)
            .show_if("smime_sign", &["true"]),
        Field::reference(
            "smime_encrypt_identity",
            "Certificate for encryption",
            IDENTITY,
        ).advanced()
        .plist("SMIMEEncryptionCertificateUUID")
        .help("Decrypts mail to this account. Outgoing mail carries its public part so that others can reply encrypted."),
        Field::bool("smime_encrypt", "Encrypt outgoing mail by default", false).advanced()
            .plist("SMIMEEncryptByDefault")
            .help("Works only for recipients whose certificate the device knows."),
        Field::bool(
            "smime_encrypt_switch",
            "Let the user decide on encryption per message",
            false,
        ).advanced()
        .plist("SMIMEEnableEncryptionPerMessageSwitch"),
    ]
}

/// DNS servers inside the tunnel. `render` adds the protocol.
fn vpn_dns() -> Vec<Field> {
    vec![
        Field::list("dns_servers", "DNS servers", Format::Host)
            .advanced()
            .plist("DNS.ServerAddresses")
            .help("IP addresses, one per line. Leave empty to use what the VPN server announces.")
            .group("DNS"),
        Field::list("dns_match_domains", "Only for these domains", Format::Host)
            .advanced()
            .plist("DNS.SupplementalMatchDomains")
            .help("One per line. Leave empty to use the servers for all queries."),
        Field::list("dns_search_domains", "Search domains", Format::Host)
            .advanced()
            .plist("DNS.SearchDomains")
            .help("One per line. Completes short names such as “nas”."),
    ]
}

/// What stays outside although all traffic goes through the VPN. The defaults are those of iOS.
fn vpn_exclusions() -> Vec<Field> {
    [
        (
            "exclude_local",
            "Keep the local network outside",
            "IKEv2.ExcludeLocalNetworks",
        ),
        (
            "exclude_cellular_services",
            "Keep cellular services outside (Wi-Fi Calling, MMS, voicemail)",
            "IKEv2.ExcludeCellularServices",
        ),
        (
            "exclude_apns",
            "Keep push notifications outside",
            "IKEv2.ExcludeAPNs",
        ),
        (
            "exclude_devices",
            "Keep connected devices outside (USB, Wi-Fi)",
            "IKEv2.ExcludeDeviceCommunication",
        ),
    ]
    .into_iter()
    .map(|(key, label, plist)| {
        Field::flag(key, label, true)
            .plist(plist)
            .advanced()
            .show_if("all_traffic", &["true"])
    })
    .collect()
}

const SUBJECT_HELP: &str =
    "One part per line, for example CN=robin and O=Example. The server may override it.";
const KEY_USAGES: &[(&str, &str)] = &[
    ("5", "Signing and encryption"),
    ("1", "Signing"),
    ("4", "Encryption"),
];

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
                ).advanced()
                .plist("MailNumberOfPastDaysToSync")
                .encode(Encode::Int),
                Field::bool("mail", "Mail", true).advanced().plist("EnableMail").group("Services"),
                Field::bool("contacts", "Contacts", true).advanced().plist("EnableContacts"),
                Field::bool("calendars", "Calendars", true).advanced().plist("EnableCalendars"),
                Field::bool("reminders", "Reminders", true).advanced().plist("EnableReminders"),
                Field::bool("notes", "Notes", true).advanced().plist("EnableNotes"),
                Field::bool(
                    "prevent_move",
                    "Do not allow moving mail to other accounts",
                    false,
                ).advanced()
                .plist("PreventMove")
                .group("Rules"),
                prevent_app_sheet(),
                exclude_recents(),
                Field::bool("mail_drop", "Allow Mail Drop", false).advanced().plist("allowMailDrop"),
            ]
            .into_iter()
            .chain(smime())
            .chain([account_vpn()])
            .collect(),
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
                ).advanced()
                .plist("LDAPSearchSettings.0.LDAPSearchSettingScope"),
                account_vpn(),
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
                account_vpn(),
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
                Field::text("outer_identity", "Outer identity").advanced()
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
            ]
            .into_iter()
            .chain(wifi_proxy())
            .collect(),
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
            fields: ikev2()
                .into_iter()
                .chain(on_demand())
                .chain([Field::flag(
                    "all_traffic",
                    "Send all traffic through the VPN",
                    false,
                )
                .plist("IKEv2.IncludeAllNetworks")])
                .chain(vpn_exclusions())
                .chain(vpn_dns())
                .collect(),
        },
        Kind {
            id: "vpn_domains",
            label: "VPN for single domains and accounts (IKEv2)",
            category: "Network",
            group: "network",
            notice: Some(
                "Only the domains below, opened in Safari, and accounts that select this VPN go through the tunnel; \
                 everything else connects directly. The device connects on its own when it is needed. \
                 Choosing single apps is possible only with an MDM.",
            ),
            summary: "name",
            payload_type: "com.apple.vpn.managed.applayer",
            fixed: vec![
                ("VPNType", json!("IKEv2")),
                ("OnDemandMatchAppEnabled", json!(true)),
            ],
            fields: ikev2()
                .into_iter()
                .chain([
                    Field::list("safari_domains", "Domains in Safari", Format::Host)
                        .plist("SafariDomains")
                        .help("One per line, for example intranet.example.org.")
                        .group("What uses the VPN"),
                    Field::list("excluded_domains", "Never for these domains", Format::Host).advanced()
                        .plist("ExcludedDomains")
                        .help("One per line."),
                ])
                .chain(vpn_dns())
                .collect(),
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
            ]
            .into_iter()
            // Without a certificate the device would have to ask for the shared secret or password.
            .chain(on_demand().into_iter().map(|field| match field.key {
                "on_demand" => field.show_if("auth", &["Certificate"]),
                _ => field,
            }))
            .chain(vpn_dns())
            .collect(),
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
            ]
            .into_iter()
            .chain(vpn_dns())
            .collect(),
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
            ]
            .into_iter()
            .chain(on_demand())
            .collect(),
        },
        Kind {
            id: "dns",
            label: "Encrypted DNS",
            category: "Network",
            group: "network",
            notice: Some(
                "Needs iOS 27 or later. Applies to the whole device unless a VPN sets its own DNS servers.",
            ),
            summary: "name",
            payload_type: "com.apple.configuration.network.dns-settings",
            fixed: vec![],
            fields: vec![
                Field::text("name", "Name")
                    .plist("VisibleName")
                    .required()
                    .help("Shown on the device in the DNS settings."),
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
                Field::list("addresses", "Server IP addresses", Format::Host).advanced()
                    .plist("DNSSettings.ServerAddresses")
                    .help("One per line. Only needed if the server name cannot be resolved otherwise."),
                Field::list("match_domains", "Only for these domains", Format::Host).advanced()
                    .plist("DNSSettings.SupplementalMatchDomains")
                    .help("One per line. Leave empty to use the server for all queries."),
                Field::list("exclude_ssids", "Except in these Wi-Fi networks", Format::Plain)
                    .help("One SSID per line. In these networks the device uses the DNS server of the network, for example at home."),
                Field::bool("failover", "Fall back to the DNS server of the network", false).advanced()
                    .plist("DNSSettings.AllowFailover")
                    .help("Used when the encrypted server cannot be reached. Queries are then not encrypted."),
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
                ).advanced()
                .plist("APNs.0.AuthenticationType"),
                Field::text("username", "User name").plist("APNs.0.Username"),
                Field::secret("password", "Password").plist("APNs.0.Password"),
                Field::formatted("proxy", "Proxy server", Format::Host).advanced().plist("APNs.0.ProxyServer"),
                Field::port("proxy_port", "Proxy port").advanced().plist("APNs.0.ProxyPort"),
            ],
        },
        Kind {
            id: "passcode",
            label: "Passcode policy",
            category: "Device",
            group: "device",
            notice: Some(
                "The device requires a passcode as long as the profile is installed. \
                 If the current one does not meet the rules, the device asks for a new one after installation.",
            ),
            summary: "min_length",
            payload_type: "com.apple.configuration.passcode.settings",
            fixed: vec![("RequirePasscode", json!(true))],
            fields: vec![
                Field::bool("complex", "Forbid simple passcodes (1234, 1111)", false)
                    .plist("RequireComplexPasscode"),
                Field::bool("alphanumeric", "Require letters and digits", false)
                    .plist("RequireAlphanumericPasscode"),
                Field::number("min_length", "Minimum length", 0, 16).plist("MinimumLength"),
                Field::number("min_complex", "Minimum number of special characters", 0, 4).advanced()
                    .plist("MinimumComplexCharacters"),
                Field::number("max_inactivity", "Auto-lock after at most (minutes)", 0, 15)
                    .plist("MaximumInactivityInMinutes")
                    .group("Lock"),
                Field::number("grace", "Unlock without passcode for at most (minutes)", 0, 240).advanced()
                    .plist("MaximumGracePeriodInMinutes"),
                Field::number("max_failed", "Failed attempts before the device is erased", 2, 11)
                    .plist("MaximumFailedAttempts")
                    .help("Leave empty so that nothing is erased."),
                Field::number("max_age", "Change passcode after (days)", 1, 730).advanced()
                    .plist("MaximumPasscodeAgeInDays")
                    .group("Rotation"),
                Field::number("history", "Do not reuse recent passcodes (count)", 1, 50).advanced()
                    .plist("PasscodeReuseLimit"),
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
            summary: "allowScreenShot",
            payload_type: "com.apple.applicationaccess",
            fixed: vec![],
            fields: vec![
                restriction("allowScreenShot", "Allow screenshots and screen recording").group("Device"),
                restriction("allowEnterpriseAppTrust", "Allow trusting new enterprise app authors"),
                restriction("allowUntrustedTLSPrompt", "Allow users to accept untrusted TLS certificates")
                    .help("When cleared, the device rejects such connections without asking."),
                restriction("allowLockScreenControlCenter", "Show Control Center in Lock Screen").group("Lock Screen"),
                restriction("allowLockScreenNotificationsView", "Show Notification Center in Lock Screen"),
                restriction("allowLockScreenTodayView", "Show Today view in Lock Screen"),
                restriction("allowPassbookWhileLocked", "Allow Wallet while locked"),
                restriction("allowDiagnosticSubmission", "Allow sending diagnostic and usage data to Apple").group("Privacy"),
                restriction("allowApplePersonalizedAdvertising", "Allow personalized ads delivered by Apple"),
                force("forceLimitAdTracking", "Force limited ad tracking"),
                force("forceEncryptedBackup", "Force encrypted backups"),
                force("forceWatchWristDetection", "Force Apple Watch wrist detection"),
                force("forceAirPlayOutgoingRequestsPairingPassword", "Require pairing password for outgoing AirPlay requests"),
                force("safariForceFraudWarning", "Force fraud warning").group("Safari"),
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
                        accept: ".ttf,.otf",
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
                Field::text("path", "Path").advanced()
                    .plist("AirPrint.0.ResourcePath")
                    .required()
                    .default(json!("/ipp/print"))
                    .help("Found in the printer’s network details, often /ipp/print."),
                Field::number("port", "Port", 0, 65535).advanced()
                    .plist("AirPrint.0.Port")
                    .help("Leave empty for the default port."),
                Field::bool("tls", "Encrypted connection (TLS)", false).advanced()
                    .plist("AirPrint.0.ForceTLS"),
            ],
        },
        Kind {
            id: "scep",
            label: "Certificate from a SCEP server",
            category: "Certificates",
            group: "certificates",
            notice: Some(
                "The device creates the key itself and requests the certificate during installation. \
                 It must be able to reach the server at that moment.",
            ),
            summary: "url",
            payload_type: "com.apple.security.scep",
            fixed: vec![("PayloadContent.Key Type", json!("RSA"))],
            fields: vec![
                Field::formatted("url", "Server address", Format::HttpUrl)
                    .plist("PayloadContent.URL")
                    .required(),
                Field::text("ca_name", "Name of the CA").advanced()
                    .plist("PayloadContent.Name")
                    .help("Only needed if the server offers several."),
                Field::secret("challenge", "Challenge password").plist("PayloadContent.Challenge"),
                Field::list("subject", "Subject", Format::Subject)
                    .plist("PayloadContent.Subject")
                    .encode(Encode::Subject)
                    .help(SUBJECT_HELP)
                    .group("Certificate"),
                Field::formatted("san_email", "Email address", Format::Email).advanced()
                    .plist("PayloadContent.SubjectAltName.rfc822Name"),
                Field::text("san_dns", "DNS name").advanced()
                    .plist("PayloadContent.SubjectAltName.dNSName"),
                Field::text("san_upn", "User principal name (UPN)").advanced()
                    .plist("PayloadContent.SubjectAltName.ntPrincipalName"),
                Field::select(
                    "key_size",
                    "Key size",
                    &[("2048", "2048 bits"), ("4096", "4096 bits")],
                    "2048",
                ).advanced()
                .plist("PayloadContent.Keysize")
                .encode(Encode::Int)
                .group("Key"),
                Field::select("key_usage", "Key usage", KEY_USAGES, "5").advanced()
                    .plist("PayloadContent.Key Usage")
                    .encode(Encode::Int),
                Field::bool("extractable", "Key may be exported", false).advanced()
                    .plist("PayloadContent.KeyIsExtractable"),
            ],
        },
        Kind {
            id: "acme",
            label: "Certificate from an ACME server",
            category: "Certificates",
            group: "certificates",
            notice: Some(
                "For a CA of your own that supports the challenge “device-attest-01”, such as step-ca; Let’s Encrypt does not issue \
                 certificates for devices. The device must be able to reach the server during installation.",
            ),
            summary: "url",
            payload_type: "com.apple.security.acme",
            fixed: vec![("KeyType", json!("ECSECPrimeRandom"))],
            fields: vec![
                Field::formatted("url", "Directory address", Format::HttpUrl)
                    .plist("DirectoryURL")
                    .required()
                    .help("Must start with https://."),
                Field::secret("client_identifier", "Client identifier")
                    .plist("ClientIdentifier")
                    .required()
                    .help("Tells the server which device is asking. Use a value of its own for each device."),
                Field::list("subject", "Subject", Format::Subject)
                    .plist("Subject")
                    .encode(Encode::Subject)
                    .required()
                    .help(SUBJECT_HELP)
                    .group("Certificate"),
                Field::formatted("san_email", "Email address", Format::Email).advanced()
                    .plist("SubjectAltName.rfc822Name"),
                Field::text("san_dns", "DNS name").advanced().plist("SubjectAltName.dNSName"),
                Field::text("san_upn", "User principal name (UPN)").advanced()
                    .plist("SubjectAltName.ntPrincipalName"),
                Field::list("extended_usage", "Extended key usage", Format::Plain).advanced()
                    .plist("ExtendedKeyUsage")
                    .help("OIDs, one per line, for example 1.3.6.1.5.5.7.3.2 for signing in to servers."),
                Field::select(
                    "key_size",
                    "Key size",
                    &[("256", "P-256"), ("384", "P-384")],
                    "256",
                ).advanced()
                .plist("KeySize")
                .encode(Encode::Int)
                .group("Key"),
                Field::select("key_usage", "Key usage", KEY_USAGES, "5").advanced()
                    .plist("UsageFlags")
                    .encode(Encode::Int),
                Field::bool("hardware_bound", "Bind the key to the device", true).advanced()
                    .plist("HardwareBound")
                    .help("The key is created in the Secure Enclave and never leaves it."),
                Field::bool("attest", "Prove to the server that it is a genuine device", true).advanced()
                    .plist("Attest")
                    .show_if("hardware_bound", &["true"]),
            ],
        },
        Kind {
            id: "airplay",
            label: "AirPlay password",
            category: "Device",
            group: "device",
            notice: Some(
                "Stores the password of an AirPlay destination, such as an Apple TV. Add one payload per destination.",
            ),
            summary: "device",
            payload_type: "com.apple.airplay",
            fixed: vec![],
            fields: vec![
                Field::text("device", "Name of the destination")
                    .plist("Passwords.0.DeviceName")
                    .required()
                    .help("Exactly as it appears in the AirPlay list."),
                Field::secret("password", "Password")
                    .plist("Passwords.0.Password")
                    .required(),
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
