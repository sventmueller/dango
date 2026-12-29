//! A mailbox on its way through the sheet that connects it: the servers of the common providers, found by the domain of
//! the address, and what the user typed.

use ide_connectors::wire::{MailServer, Mailbox, Tls};
use ide_core::explain::Explained;
use splat_i18n::{t, tf};

/// A server as its fields show it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Server {
    pub host: String,
    pub port: String,
    pub starttls: bool,
}

/// What of a provider the user has to know before the password works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Needs {
    ICloudPassword,
    GooglePassword,
    /// IMAP is off in the account until the user allows it.
    Access(&'static str),
}

struct Provider {
    domains: &'static [&'static str],
    imap: &'static str,
    smtp: &'static str,
    needs: Needs,
}

/// Every one takes IMAP encrypted from the first byte on 993 and SMTP with STARTTLS on 587.
const PROVIDERS: [Provider; 5] = [
    Provider {
        domains: &["icloud.com", "me.com", "mac.com"],
        imap: "imap.mail.me.com",
        smtp: "smtp.mail.me.com",
        needs: Needs::ICloudPassword,
    },
    Provider {
        domains: &["gmail.com", "googlemail.com"],
        imap: "imap.gmail.com",
        smtp: "smtp.gmail.com",
        needs: Needs::GooglePassword,
    },
    Provider {
        domains: &["gmx.de", "gmx.net", "gmx.at", "gmx.ch"],
        imap: "imap.gmx.net",
        smtp: "mail.gmx.net",
        needs: Needs::Access("GMX"),
    },
    Provider {
        domains: &["gmx.com", "gmx.us", "gmx.co.uk", "gmx.fr", "gmx.es"],
        imap: "imap.gmx.com",
        smtp: "mail.gmx.com",
        needs: Needs::Access("GMX"),
    },
    Provider {
        domains: &["web.de"],
        imap: "imap.web.de",
        smtp: "smtp.web.de",
        needs: Needs::Access("WEB.DE"),
    },
];

/// The domains of Microsoft's own mailboxes, which take no password over IMAP and SMTP since September 2024.
const MICROSOFT: [&str; 7] = [
    "outlook.com",
    "outlook.de",
    "hotmail.com",
    "hotmail.de",
    "live.com",
    "live.de",
    "msn.com",
];

fn domain(address: &str) -> String {
    let domain = address.trim().rsplit_once('@').map(|(_, domain)| domain);
    domain.unwrap_or_default().to_lowercase()
}

fn provider(address: &str) -> Option<&'static Provider> {
    let domain = domain(address);
    PROVIDERS.iter().find(|one| one.domains.contains(&domain.as_str()))
}

/// Whether the provider of `address` lets nobody in with a password.
pub(crate) fn takes_no_password(address: &str) -> bool {
    MICROSOFT.contains(&domain(address).as_str())
}

fn no_password() -> String {
    t("Outlook.com nimmt keine Anmeldung mit Passwort mehr an, auch nicht mit einem App-Passwort. Dieses Postfach lässt sich deshalb nicht verbinden.").to_owned()
}

/// What the user has to know about the provider of `address`; none where nothing is known.
pub(crate) fn hint(address: &str) -> Option<String> {
    if takes_no_password(address) {
        return Some(no_password());
    }
    Some(match provider(address)?.needs {
        Needs::ICloudPassword => {
            t("iCloud braucht ein app-spezifisches Passwort. Du legst es auf account.apple.com an.").to_owned()
        }
        Needs::GooglePassword => t(
            "Gmail braucht ein App-Passwort. Du legst es in deinem Google-Konto an, sobald die Bestätigung in zwei Schritten eingeschaltet ist.",
        )
        .to_owned(),
        Needs::Access(name) => tf(
            "Erlaube zuerst in den E-Mail-Einstellungen von {} den Zugriff über POP3 und IMAP.",
            &[name],
        ),
    })
}

/// The servers for receiving and sending of the provider of `address`; without hosts where it is not known.
pub(crate) fn servers(address: &str) -> [Server; 2] {
    let known = provider(address);
    let server = |host: Option<&str>, port: &str, starttls| Server {
        host: host.unwrap_or_default().to_owned(),
        port: port.to_owned(),
        starttls,
    };
    [
        server(known.map(|one| one.imap), "993", false),
        server(known.map(|one| one.smtp), "587", true),
    ]
}

/// What stands in the fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Draft {
    pub address: String,
    pub imap: Server,
    pub smtp: Server,
    /// The name both servers know the user by; empty where it is the address.
    pub user: String,
    /// The senders agents see mails of, with commas or on lines of their own.
    pub allowed: String,
}

/// The field something is wrong in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Address,
    Imap,
    Smtp,
}

fn read(server: &Server) -> Option<MailServer> {
    let host = server.host.trim();
    let port = server.port.trim().parse().ok().filter(|port| *port != 0)?;
    (!host.is_empty()).then(|| MailServer {
        host: host.to_owned(),
        port,
        tls: if server.starttls { Tls::Starttls } else { Tls::FromStart },
    })
}

impl Draft {
    /// The mailbox as the server takes it, which checks the rest, or what is missing.
    pub(crate) fn mailbox(&self) -> Result<Mailbox, (Field, Explained)> {
        let missing = |field, why: &str| (field, Explained(why.to_owned()));
        let address = self.address.trim();
        if domain(address).is_empty() {
            return Err(missing(Field::Address, t("Gib die E-Mail-Adresse des Postfachs ein.")));
        }
        if takes_no_password(address) {
            return Err((Field::Address, Explained(no_password())));
        }
        let imap = read(&self.imap)
            .ok_or_else(|| missing(Field::Imap, t("Gib den Server für den Empfang mit seinem Port ein.")))?;
        let smtp = read(&self.smtp)
            .ok_or_else(|| missing(Field::Smtp, t("Gib den Server für den Versand mit seinem Port ein.")))?;
        let user = Some(self.user.trim()).filter(|user| !user.is_empty());
        let allowed = self.allowed.split([',', ';', '\n']).map(str::trim);
        Ok(Mailbox {
            imap,
            smtp,
            user: user.unwrap_or(address).to_owned(),
            sender: address.to_owned(),
            allowed: allowed.filter(|one| !one.is_empty()).map(str::to_owned).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(address: &str) -> Draft {
        let [imap, smtp] = servers(address);
        Draft {
            address: address.into(),
            imap,
            smtp,
            ..Draft::default()
        }
    }

    #[test]
    fn a_known_provider_needs_no_more_than_the_address() {
        let mailbox = draft(" Ann@iCloud.com ").mailbox().unwrap();
        assert_eq!(
            (mailbox.imap.host.as_str(), mailbox.imap.port),
            ("imap.mail.me.com", 993)
        );
        assert_eq!((mailbox.smtp.port, mailbox.smtp.tls), (587, Tls::Starttls));
        assert_eq!(
            (mailbox.user.as_str(), mailbox.sender.as_str()),
            ("Ann@iCloud.com", "Ann@iCloud.com")
        );
        for one in PROVIDERS.iter().flat_map(|one| one.domains) {
            let address = format!("a@{one}");
            assert!(draft(&address).mailbox().is_ok() && hint(&address).is_some(), "{one}");
        }
    }

    #[test]
    fn a_mailbox_without_password_sign_in_is_refused_with_the_reason() {
        let (field, why) = draft("a@hotmail.com").mailbox().unwrap_err();
        assert_eq!(field, Field::Address);
        assert_eq!(Some(why.0), hint("a@hotmail.com"));
    }

    #[test]
    fn another_one_needs_its_servers() {
        let mut own = draft("ann@example.com");
        assert_eq!(hint(&own.address), None);
        assert_eq!(own.mailbox().unwrap_err().0, Field::Imap);
        own.imap.host = "mail.example.com".into();
        own.smtp = Server {
            host: "mail.example.com".into(),
            port: "465x".into(),
            starttls: false,
        };
        assert_eq!(own.mailbox().unwrap_err().0, Field::Smtp);
        own.smtp.port = " 465 ".into();
        own.user = "ann".into();
        own.allowed = "bob@example.com, @example.org\n".into();
        let mailbox = own.mailbox().unwrap();
        assert_eq!((mailbox.user.as_str(), mailbox.smtp.tls), ("ann", Tls::FromStart));
        assert_eq!(mailbox.allowed, ["bob@example.com", "@example.org"]);
        assert_eq!(draft("ann").mailbox().unwrap_err().0, Field::Address);
    }
}
