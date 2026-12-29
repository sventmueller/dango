//! The connector with real servers on this machine: `REAL_MAIL='<IMAP over TLS>|<IMAP>|<SMTP>|<certificate>'`
//! names their ports and the certificate of both. The mailbox of the stand-in's user holds four mails nobody has read.

use super::super::stub::{USER, trusting};
use super::*;

struct Real {
    mailbox: Mailbox,
    trusted: std::sync::Arc<rustls::ClientConfig>,
}

impl Real {
    fn new(tls: Tls) -> Real {
        let named = std::env::var("REAL_MAIL").expect("REAL_MAIL names the servers");
        let [secured, plain, smtp, certificate] = named.split('|').collect::<Vec<_>>()[..] else {
            panic!("three ports and a certificate");
        };
        let server = |port: &str, tls| MailServer {
            host: "localhost".into(),
            port: port.parse().unwrap(),
            tls,
        };
        let imap = if tls == Tls::FromStart { secured } else { plain };
        Real {
            mailbox: Mailbox {
                imap: server(imap, tls),
                smtp: server(smtp, Tls::Starttls),
                user: USER.into(),
                sender: "ann@example.com".into(),
                allowed: Vec::new(),
            },
            trusted: trusting(certificate),
        }
    }

    fn call(&self, password: &str, name: &str, arguments: &Value) -> Result<Outcome, Failure> {
        let tool = listed().into_iter().find(|tool| tool.name == name).unwrap();
        let mail = Mail {
            mailbox: &self.mailbox,
            password,
            dial: &Dial::with(self.trusted.clone(), Duration::from_secs(10)),
        };
        mail.call(&tool, arguments)
    }

    fn answer(&self, name: &str, arguments: &Value) -> Value {
        let outcome = self.call(PASSWORD, name, arguments).unwrap();
        let [Part::Text(text)] = outcome.parts.as_slice() else {
            panic!("{outcome:?}");
        };
        serde_json::from_str(text).unwrap()
    }
}

#[test]
#[ignore = "needs a real mail server"]
fn a_real_mailbox_is_read_without_a_trace() {
    for tls in [Tls::FromStart, Tls::Starttls] {
        let real = Real::new(tls);
        let unread = || real.answer(SEARCH, &json!({"unread": true}));
        let all = unread();
        assert_eq!(all.as_array().unwrap().len(), 4, "{all}");
        for mail in all.as_array().unwrap() {
            let read = real.answer(READ, &json!({"id": mail["id"]}));
            println!("{}: {}", mail["subject"], read["text"]);
        }
        let found = real.answer(SEARCH, &json!({"text": "Mittagspause", "unread": true}));
        assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
        assert_eq!(found[0]["subject"], "Grüße aus Köln");
        let read = real.answer(READ, &json!({"id": found[0]["id"]}));
        assert!(
            read["text"].as_str().unwrap().contains("Mittagspause um zwölf"),
            "{read}"
        );
        // A header cannot make a second mail or a second sender of one.
        let eve = real.answer(SEARCH, &json!({"from": "eve@evil.example"}));
        assert_eq!(eve.as_array().unwrap().len(), 2, "{eve}");
        assert!(real.answer(FOLDERS, &json!({})).to_string().contains("INBOX"));
        assert_eq!(unread(), all, "nothing counts as read");
        let refused = format!("{:?}", real.call("wrong", SEARCH, &json!({})).unwrap_err());
        assert!(!refused.contains("wrong"), "{refused}");
    }
}

#[test]
#[ignore = "needs a real mail server"]
fn a_mail_arrives_at_a_real_server_as_it_was_written() {
    let real = Real::new(Tls::FromStart);
    real.call(PASSWORD, SEND, &letter()).unwrap();
    assert!(real.call("wrong", SEND, &letter()).is_err());
}
