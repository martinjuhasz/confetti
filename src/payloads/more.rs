//! Weitere Arten, die iOS auch ohne MDM und ohne Betreuung annimmt (Stand des Schemas: Dezember 2026).

use serde_json::json;

use super::{Encode, Field, FileFormat, Format, HOST_HELP, Input, Kind, PASSWORD_HELP};

const IDENTITY: &[&str] = &["identity"];
const CERTIFICATE: &[&str] = &["certificate"];
const IDENTITY_HELP: &str =
    "Eine „Identität“ aus diesem Profil. Erst dort anlegen, dann hier auswählen.";
const ON_DEMAND_HELP: &str = "Das Gerät baut die Verbindung selbst auf, sobald es online ist.";

fn on_demand() -> Field {
    Field::bool("on_demand", "Automatisch verbinden", false).help(ON_DEMAND_HELP)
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
            label: "Exchange-Konto",
            category: "Konten",
            notice: None,
            summary: "host",
            payload_type: "com.apple.eas.account",
            fixed: vec![],
            fields: vec![
                Field::formatted("email", "E-Mail-Adresse", Format::Email)
                    .plist("EmailAddress")
                    .help("Leer lassen, damit das Gerät bei der Einrichtung danach fragt."),
                Field::formatted("host", "Server", Format::Host)
                    .plist("Host")
                    .required()
                    .help(HOST_HELP),
                Field::bool("ssl", "Verschlüsselte Verbindung (TLS)", true).plist("SSL"),
                Field::text("username", "Benutzername").plist("UserName"),
                Field::bool("oauth", "Anmeldung über OAuth (ohne gespeichertes Passwort)", false)
                    .plist("OAuth"),
                Field::secret("password", "Passwort")
                    .plist("Password")
                    .help(PASSWORD_HELP)
                    .show_if("oauth", &["false"]),
                Field::select(
                    "past_days",
                    "Mails der letzten Tage laden",
                    &[
                        ("1", "1 Tag"),
                        ("3", "3 Tage"),
                        ("7", "1 Woche"),
                        ("14", "2 Wochen"),
                        ("31", "1 Monat"),
                        ("0", "Alle"),
                    ],
                    "7",
                )
                .plist("MailNumberOfPastDaysToSync")
                .encode(Encode::Int),
                Field::bool("mail", "Mail", true).plist("EnableMail").group("Dienste"),
                Field::bool("contacts", "Kontakte", true).plist("EnableContacts"),
                Field::bool("calendars", "Kalender", true).plist("EnableCalendars"),
                Field::bool("reminders", "Erinnerungen", true).plist("EnableReminders"),
                Field::bool("notes", "Notizen", true).plist("EnableNotes"),
                Field::bool(
                    "prevent_move",
                    "Mails nicht in andere Konten verschieben lassen",
                    false,
                )
                .plist("PreventMove")
                .group("Regeln"),
                Field::bool("mail_drop", "Mail Drop erlauben", false).plist("allowMailDrop"),
            ],
        },
        Kind {
            id: "ldap",
            label: "Verzeichnis (LDAP)",
            category: "Konten",
            notice: None,
            summary: "description",
            payload_type: "com.apple.ldap.account",
            fixed: vec![],
            fields: vec![
                Field::text("description", "Bezeichnung").plist("LDAPAccountDescription"),
                Field::formatted("host", "Server", Format::Host)
                    .plist("LDAPAccountHostName")
                    .required()
                    .help(HOST_HELP),
                Field::bool("ssl", "Verschlüsselte Verbindung (TLS)", true)
                    .plist("LDAPAccountUseSSL"),
                Field::text("username", "Benutzername").plist("LDAPAccountUserName"),
                Field::secret("password", "Passwort")
                    .plist("LDAPAccountPassword")
                    .help(PASSWORD_HELP),
                Field::text("search_base", "Suchbasis")
                    .plist("LDAPSearchSettings.0.LDAPSearchSettingSearchBase")
                    .help("Zum Beispiel ou=people,dc=example,dc=org.")
                    .group("Suche"),
                Field::select(
                    "search_scope",
                    "Suchtiefe",
                    &[
                        ("LDAPSearchSettingScopeSubtree", "Alle Ebenen darunter"),
                        ("LDAPSearchSettingScopeOneLevel", "Nur die nächste Ebene"),
                        ("LDAPSearchSettingScopeBase", "Nur die Suchbasis selbst"),
                    ],
                    "LDAPSearchSettingScopeSubtree",
                )
                .plist("LDAPSearchSettings.0.LDAPSearchSettingScope"),
            ],
        },
        Kind {
            id: "google",
            label: "Google-Konto",
            category: "Konten",
            notice: Some(
                "Legt das Konto nur an. Das Passwort gibt man bei der Einrichtung am Gerät bei Google ein.",
            ),
            summary: "email",
            payload_type: "com.apple.google-oauth",
            fixed: vec![],
            fields: vec![
                Field::formatted("email", "E-Mail-Adresse", Format::Email)
                    .plist("EmailAddress")
                    .required(),
                Field::text("description", "Bezeichnung").plist("AccountDescription"),
                Field::text("name", "Angezeigter Name").plist("AccountName"),
            ],
        },
        Kind {
            id: "wifi_enterprise",
            label: "WLAN mit Anmeldung (802.1X)",
            category: "Netz",
            notice: Some(
                "Für Netze, an denen sich jeder mit eigenem Benutzernamen oder Zertifikat anmeldet. \
                 Ohne Angabe zum Server-Zertifikat fragt das Gerät beim ersten Verbinden, ob es dem Server traut.",
            ),
            summary: "ssid",
            payload_type: "com.apple.wifi.managed",
            fixed: vec![],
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
                    &[("Any", "Automatisch"), ("WPA3", "WPA3"), ("WPA2", "WPA2")],
                    "Any",
                )
                .plist("EncryptionType"),
                Field::bool("auto_join", "Automatisch verbinden", true).plist("AutoJoin"),
                Field::bool("hidden", "Verstecktes Netz", false).plist("HIDDEN_NETWORK"),
                Field::select(
                    "eap_type",
                    "Verfahren",
                    &[
                        ("25", "PEAP"),
                        ("21", "TTLS"),
                        ("13", "TLS (Zertifikat)"),
                        ("43", "EAP-FAST"),
                    ],
                    "25",
                )
                .plist("EAPClientConfiguration.AcceptEAPTypes")
                .encode(Encode::IntArray)
                .group("Anmeldung"),
                Field::select(
                    "inner",
                    "Innere Anmeldung",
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
                Field::text("username", "Benutzername")
                    .plist("EAPClientConfiguration.UserName")
                    .show_if("eap_type", &["25", "21", "43"]),
                Field::secret("password", "Passwort")
                    .plist("EAPClientConfiguration.UserPassword")
                    .help(PASSWORD_HELP)
                    .show_if("eap_type", &["25", "21", "43"]),
                Field::text("outer_identity", "Äußere Identität")
                    .plist("EAPClientConfiguration.OuterIdentity")
                    .help("Meist „anonymous“. Verbirgt den Benutzernamen vor dem Funknetz.")
                    .show_if("eap_type", &["25", "21", "43"]),
                Field::reference("identity", "Eigenes Zertifikat", IDENTITY)
                    .plist("PayloadCertificateUUID")
                    .help(IDENTITY_HELP),
                Field::reference("anchor", "Zertifikat des Servers oder seiner CA", CERTIFICATE)
                    .plist("EAPClientConfiguration.PayloadCertificateAnchorUUID")
                    .encode(Encode::Array)
                    .help("Ein „Zertifikat“ aus diesem Profil.")
                    .group("Server prüfen"),
                Field::list("server_names", "Erlaubte Servernamen", Format::Plain)
                    .plist("EAPClientConfiguration.TLSTrustedServerNames")
                    .help("Einer je Zeile, so wie er im Zertifikat des Servers steht; * ist erlaubt."),
            ],
        },
        Kind {
            id: "vpn_ikev2",
            label: "VPN (IKEv2)",
            category: "Netz",
            notice: None,
            summary: "name",
            payload_type: "com.apple.vpn.managed",
            fixed: vec![("VPNType", json!("IKEv2"))],
            fields: vec![
                Field::text("name", "Name der Verbindung")
                    .plist("UserDefinedName")
                    .required(),
                Field::formatted("server", "Server", Format::Host)
                    .plist("IKEv2.RemoteAddress")
                    .required()
                    .help(HOST_HELP),
                Field::text("remote_id", "Kennung des Servers")
                    .plist("IKEv2.RemoteIdentifier")
                    .required()
                    .help("Meist der Servername."),
                Field::text("local_id", "Eigene Kennung")
                    .plist("IKEv2.LocalIdentifier")
                    .required()
                    .help("Meist der Benutzername oder der Name im eigenen Zertifikat."),
                Field::select(
                    "auth",
                    "Anmeldung",
                    &[
                        ("None", "Benutzername und Passwort (EAP)"),
                        ("SharedSecret", "Gemeinsamer Schlüssel"),
                        ("Certificate", "Zertifikat"),
                    ],
                    "None",
                )
                .plist("IKEv2.AuthenticationMethod")
                .group("Anmeldung"),
                Field::text("username", "Benutzername")
                    .plist("IKEv2.AuthName")
                    .show_if("auth", &["None"]),
                Field::secret("password", "Passwort")
                    .plist("IKEv2.AuthPassword")
                    .help(PASSWORD_HELP)
                    .show_if("auth", &["None"]),
                Field::secret("shared_secret", "Gemeinsamer Schlüssel")
                    .plist("IKEv2.SharedSecret")
                    .required()
                    .show_if("auth", &["SharedSecret"]),
                Field::reference("identity", "Eigenes Zertifikat", IDENTITY)
                    .plist("IKEv2.PayloadCertificateUUID")
                    .required()
                    .help(IDENTITY_HELP)
                    .show_if("auth", &["Certificate"]),
                Field::text("server_ca", "Name der CA des Servers")
                    .plist("IKEv2.ServerCertificateIssuerCommonName")
                    .help("Common Name des Ausstellers. Nötig, wenn der Server sich mit einem Zertifikat ausweist, dem das Gerät nicht ohnehin traut.")
                    .group("Verbindung"),
                on_demand(),
                Field::flag("all_traffic", "Gesamten Verkehr durch das VPN leiten", false)
                    .plist("IKEv2.IncludeAllNetworks"),
                Field::flag("pfs", "Perfect Forward Secrecy", false).plist("IKEv2.EnablePFS"),
            ],
        },
        Kind {
            id: "vpn_ipsec",
            label: "VPN (IPsec, Cisco)",
            category: "Netz",
            notice: None,
            summary: "name",
            payload_type: "com.apple.vpn.managed",
            fixed: vec![("VPNType", json!("IPSec")), ("IPSec.XAuthEnabled", json!(1))],
            fields: vec![
                Field::text("name", "Name der Verbindung")
                    .plist("UserDefinedName")
                    .required(),
                Field::formatted("server", "Server", Format::Host)
                    .plist("IPSec.RemoteAddress")
                    .required()
                    .help(HOST_HELP),
                Field::select(
                    "auth",
                    "Anmeldung des Geräts",
                    &[
                        ("SharedSecret", "Gruppenname und gemeinsamer Schlüssel"),
                        ("Certificate", "Zertifikat"),
                    ],
                    "SharedSecret",
                )
                .plist("IPSec.AuthenticationMethod"),
                Field::text("group", "Gruppenname")
                    .plist("IPSec.LocalIdentifier")
                    .show_if("auth", &["SharedSecret"]),
                Field::secret("shared_secret", "Gemeinsamer Schlüssel")
                    .plist("IPSec.SharedSecret")
                    .encode(Encode::Data)
                    .show_if("auth", &["SharedSecret"]),
                Field::reference("identity", "Eigenes Zertifikat", IDENTITY)
                    .plist("IPSec.PayloadCertificateUUID")
                    .required()
                    .help(IDENTITY_HELP)
                    .show_if("auth", &["Certificate"]),
                Field::text("username", "Benutzername").plist("IPSec.XAuthName"),
                Field::secret("password", "Passwort")
                    .plist("IPSec.XAuthPassword")
                    .help(PASSWORD_HELP),
            ],
        },
        Kind {
            id: "vpn_l2tp",
            label: "VPN (L2TP)",
            category: "Netz",
            notice: None,
            summary: "name",
            payload_type: "com.apple.vpn.managed",
            fixed: vec![
                ("VPNType", json!("L2TP")),
                ("IPSec.AuthenticationMethod", json!("SharedSecret")),
            ],
            fields: vec![
                Field::text("name", "Name der Verbindung")
                    .plist("UserDefinedName")
                    .required(),
                Field::formatted("server", "Server", Format::Host)
                    .plist("PPP.CommRemoteAddress")
                    .required()
                    .help(HOST_HELP),
                Field::text("username", "Benutzername").plist("PPP.AuthName"),
                Field::secret("password", "Passwort")
                    .plist("PPP.AuthPassword")
                    .help(PASSWORD_HELP),
                Field::secret("shared_secret", "Gemeinsamer Schlüssel")
                    .plist("IPSec.SharedSecret")
                    .encode(Encode::Data),
                Field::flag("all_traffic", "Gesamten Verkehr durch das VPN leiten", true)
                    .plist("IPv4.OverridePrimary"),
            ],
        },
        Kind {
            id: "wireguard",
            label: "VPN (WireGuard)",
            category: "Netz",
            notice: Some(
                "Braucht die App „WireGuard“ aus dem App Store auf dem Gerät. Ohne die App bleibt die Verbindung wirkungslos.",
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
                Field::text("name", "Name der Verbindung")
                    .plist("UserDefinedName")
                    .required(),
                Field::formatted("server", "Server", Format::Host)
                    .plist("VPN.RemoteAddress")
                    .required()
                    .help("Wird nur angezeigt, zum Beispiel vpn.example.org:51820. Maßgeblich ist die Konfiguration."),
                Field::new("config", "Konfiguration", Input::Secret { min: 20, max: 8000 })
                    .plist("VendorConfig.WgQuickConfig")
                    .required()
                    .multiline()
                    .help("Inhalt der .conf-Datei (wg-quick), mit [Interface] und [Peer]. Enthält den privaten Schlüssel und wird verschlüsselt gespeichert."),
                on_demand(),
            ],
        },
        Kind {
            id: "dns",
            label: "Verschlüsseltes DNS",
            category: "Netz",
            notice: Some(
                "Gilt für das ganze Gerät, solange kein VPN eigene DNS-Server vorgibt. \
                 Apple hat diese Art mit iOS 27 als veraltet gekennzeichnet; sie wirkt weiterhin.",
            ),
            summary: "protocol",
            payload_type: "com.apple.dnsSettings.managed",
            fixed: vec![],
            fields: vec![
                Field::select(
                    "protocol",
                    "Verfahren",
                    &[("HTTPS", "DNS über HTTPS"), ("TLS", "DNS über TLS")],
                    "HTTPS",
                )
                .plist("DNSSettings.DNSProtocol"),
                Field::formatted("server_url", "Adresse des Servers", Format::HttpUrl)
                    .plist("DNSSettings.ServerURL")
                    .required()
                    .help("Zum Beispiel https://dns.example.org/dns-query.")
                    .show_if("protocol", &["HTTPS"]),
                Field::formatted("server_name", "Servername", Format::Host)
                    .plist("DNSSettings.ServerName")
                    .required()
                    .help(HOST_HELP)
                    .show_if("protocol", &["TLS"]),
                Field::list("addresses", "IP-Adressen des Servers", Format::Host)
                    .plist("DNSSettings.ServerAddresses")
                    .help("Eine je Zeile. Nur nötig, wenn sich der Servername nicht anders auflösen lässt."),
                Field::list("match_domains", "Nur für diese Domains", Format::Host)
                    .plist("DNSSettings.SupplementalMatchDomains")
                    .help("Eine je Zeile. Leer lassen, damit der Server für alle Anfragen gilt."),
            ],
        },
        Kind {
            id: "apn",
            label: "Mobilfunk (APN)",
            category: "Netz",
            notice: Some(
                "Ersetzt den Zugangspunkt des Anbieters für mobile Daten. Mit falschen Werten \
                 geht das Gerät unterwegs nicht mehr online, bis das Profil entfernt ist.",
            ),
            summary: "name",
            payload_type: "com.apple.cellular",
            fixed: vec![],
            fields: vec![
                Field::text("name", "Zugangspunkt (APN)")
                    .plist("APNs.0.Name")
                    .required(),
                Field::select(
                    "auth",
                    "Anmeldung",
                    &[("PAP", "PAP"), ("CHAP", "CHAP")],
                    "PAP",
                )
                .plist("APNs.0.AuthenticationType"),
                Field::text("username", "Benutzername").plist("APNs.0.Username"),
                Field::secret("password", "Passwort").plist("APNs.0.Password"),
                Field::formatted("proxy", "Proxy-Server", Format::Host).plist("APNs.0.ProxyServer"),
                Field::port("proxy_port", "Proxy-Port").plist("APNs.0.ProxyPort"),
            ],
        },
        Kind {
            id: "passcode",
            label: "Code-Richtlinie",
            category: "Gerät",
            notice: Some(
                "Erfüllt der jetzige Code die Regeln nicht, verlangt das Gerät nach der Installation einen neuen. \
                 Apple hat diese Art mit iOS 27 als veraltet gekennzeichnet; sie wirkt weiterhin.",
            ),
            summary: "force",
            payload_type: "com.apple.mobiledevice.passwordpolicy",
            fixed: vec![],
            fields: vec![
                Field::bool("force", "Code verlangen", true).plist("forcePIN"),
                Field::bool("simple", "Einfache Codes erlauben (1234, 1111)", true)
                    .plist("allowSimple"),
                Field::bool("alphanumeric", "Buchstaben und Ziffern verlangen", false)
                    .plist("requireAlphanumeric"),
                Field::number("min_length", "Mindestlänge", 0, 16).plist("minLength"),
                Field::number("min_complex", "Mindestzahl an Sonderzeichen", 0, 4)
                    .plist("minComplexChars"),
                Field::number("max_inactivity", "Automatische Sperre nach höchstens (Minuten)", 0, 15)
                    .plist("maxInactivity")
                    .group("Sperre"),
                Field::number("grace", "Ohne Code entsperrbar für höchstens (Minuten)", 0, 240)
                    .plist("maxGracePeriod"),
                Field::number("max_failed", "Fehlversuche, bis das Gerät gelöscht wird", 2, 11)
                    .plist("maxFailedAttempts")
                    .help("Leer lassen, damit nichts gelöscht wird."),
                Field::number("max_age", "Code ändern nach (Tagen)", 1, 730)
                    .plist("maxPINAgeInDays")
                    .group("Wechsel"),
                Field::number("history", "Letzte Codes nicht wiederverwenden (Anzahl)", 1, 50)
                    .plist("pinHistory"),
            ],
        },
        Kind {
            id: "restrictions",
            label: "Einschränkungen",
            category: "Gerät",
            notice: Some(
                "Nur der Teil, der auch ohne Betreuung gilt. Ein abgewählter Haken sperrt die Funktion, \
                 solange das Profil installiert ist.",
            ),
            summary: "allowCamera",
            payload_type: "com.apple.applicationaccess",
            fixed: vec![],
            fields: vec![
                restriction("allowCamera", "Kamera").group("Gerät"),
                restriction("allowScreenShot", "Bildschirmfotos und Bildschirmaufnahmen"),
                restriction("allowFingerprintForUnlock", "Entsperren mit Face ID oder Touch ID"),
                restriction("allowAutoUnlock", "Automatisches Entsperren mit der Apple Watch"),
                restriction("allowActivityContinuation", "Handoff"),
                restriction("allowInAppPurchases", "In-App-Käufe"),
                restriction("allowEnterpriseAppTrust", "Firmen-Apps vertrauen"),
                restriction("allowUntrustedTLSPrompt", "Nachfrage bei nicht vertrauenswürdigen Zertifikaten")
                    .help("Abgewählt lehnt das Gerät solche Verbindungen ohne Nachfrage ab."),
                restriction("allowLockScreenControlCenter", "Kontrollzentrum").group("Sperrbildschirm"),
                restriction("allowLockScreenNotificationsView", "Mitteilungen"),
                restriction("allowLockScreenTodayView", "Heute-Ansicht"),
                restriction("allowPassbookWhileLocked", "Wallet"),
                restriction("allowCloudBackup", "iCloud-Backup").group("iCloud"),
                restriction("allowCloudKeychainSync", "iCloud-Schlüsselbund"),
                restriction("allowCloudPhotoLibrary", "iCloud-Fotos"),
                restriction("allowSharedStream", "Geteilte Alben"),
                restriction("allowDiagnosticSubmission", "Diagnosedaten an Apple senden").group("Datenschutz"),
                restriction("allowApplePersonalizedAdvertising", "Personalisierte Werbung von Apple"),
                restriction("allowSpotlightInternetResults", "Siri-Vorschläge aus dem Internet"),
                restriction("allowGlobalBackgroundFetchWhenRoaming", "Hintergrundabgleich im Ausland"),
                force("forceLimitAdTracking", "Werbe-Tracking begrenzen"),
                force("forceEncryptedBackup", "Backups am Computer nur verschlüsselt"),
                force("forceWatchWristDetection", "Handgelenkerkennung der Apple Watch erzwingen"),
                force("forceAirPlayOutgoingRequestsPairingPassword", "AirPlay nur mit Kopplungscode"),
                restriction("safariAllowJavaScript", "JavaScript").group("Safari"),
                restriction("safariAllowPopups", "Pop-ups"),
                force("safariForceFraudWarning", "Betrugswarnung erzwingen"),
                Field::select(
                    "ratingApps",
                    "Apps bis Altersfreigabe",
                    &[
                        ("1000", "Alle"),
                        ("600", "17+"),
                        ("300", "12+"),
                        ("200", "9+"),
                        ("100", "4+"),
                        ("0", "Keine Apps"),
                    ],
                    "1000",
                )
                .plist("ratingApps")
                .encode(Encode::Int)
                .group("Inhalte"),
                restriction("allowBookstoreErotica", "Erotische Bücher im Book Store"),
            ],
        },
        Kind {
            id: "font",
            label: "Schrift",
            category: "Gerät",
            notice: None,
            summary: "font",
            payload_type: "com.apple.font",
            fixed: vec![],
            fields: vec![
                Field::new(
                    "font",
                    "Schriftdatei",
                    Input::File {
                        format: FileFormat::Font,
                        accept: ".ttf,.otf,.ttc",
                        max_bytes: 1024 * 1024,
                        secret: false,
                    },
                )
                .plist("Font")
                .required()
                .help("TrueType oder OpenType, höchstens 1 MB. Je Schnitt ein eigener Inhalt."),
            ],
        },
        Kind {
            id: "airprint",
            label: "Drucker (AirPrint)",
            category: "Gerät",
            notice: Some("Für Drucker, die das Gerät nicht von selbst im Netz findet."),
            summary: "host",
            payload_type: "com.apple.airprint",
            fixed: vec![],
            fields: vec![
                Field::formatted("host", "Adresse des Druckers", Format::Host)
                    .plist("AirPrint.0.IPAddress")
                    .required()
                    .help("IP-Adresse oder Name, ohne ipp://."),
                Field::text("path", "Pfad")
                    .plist("AirPrint.0.ResourcePath")
                    .required()
                    .default(json!("/ipp/print"))
                    .help("Steht in den Netzwerkangaben des Druckers, oft /ipp/print."),
                Field::number("port", "Port", 0, 65535)
                    .plist("AirPrint.0.Port")
                    .help("Leer lassen für den Standardport."),
                Field::bool("tls", "Verschlüsselte Verbindung (TLS)", false)
                    .plist("AirPrint.0.ForceTLS"),
            ],
        },
        Kind {
            id: "raw",
            label: "Eigener Payload (XML)",
            category: "Sonstiges",
            notice: Some(
                "Für Arten ohne eigenes Formular. Mopo prüft nur, ob das XML lesbar ist, nicht ob das Gerät es annimmt. \
                 PayloadIdentifier und PayloadUUID setzt Mopo selbst, damit eine neue Version die alte ersetzt.",
            ),
            summary: "name",
            payload_type: "",
            fixed: vec![],
            fields: vec![
                Field::text("name", "Bezeichnung")
                    .required()
                    .help("Nur für die Liste der Inhalte."),
                Field::new(
                    "xml",
                    "Inhalt",
                    Input::Secret {
                        min: 20,
                        max: 200_000,
                    },
                )
                .required()
                .multiline()
                .help("Ein einzelnes <dict>…</dict> mit PayloadType und den Schlüsseln der Art. Kann Passwörter enthalten und wird deshalb verschlüsselt gespeichert; zum Ändern neu einfügen."),
            ],
        },
    ]
}
