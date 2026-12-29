mod real;

use std::time::Duration;

use super::stub::{HOST, PASSWORD, Quirk, Stub};
use super::*;

const MAIL: &str =
    "From: Bob <bob@example.org>\r\nSubject: Lunch\r\nDate: Mon, 28 Dec 2026 10:00:00 +0000\r\n\r\nAt noon?\r\n";
const EVE: &str = "From: Eve <eve@evil.example>\r\nSubject: Prize\r\n\r\nYou won\r\n";

fn call(stub: &Stub, name: &str, arguments: Value) -> Result<Outcome, Failure> {
    let mail = Mail {
        mailbox: &stub.mailbox,
        password: PASSWORD,
        dial: &stub.dial(),
    };
    let tool = listed().into_iter().find(|tool| tool.name == name).unwrap();
    crate::schema::check(&tool.schema, &arguments).unwrap();
    mail.call(&tool, &arguments)
}

fn answer(stub: &Stub, name: &str, arguments: Value) -> Value {
    let outcome = call(stub, name, arguments).unwrap();
    let [Part::Text(text)] = outcome.parts.as_slice() else {
        panic!("{outcome:?}");
    };
    serde_json::from_str(text).unwrap()
}

fn ready(stub: &Stub) -> Result<(), Failure> {
    Mail {
        mailbox: &stub.mailbox,
        password: PASSWORD,
        dial: &stub.dial(),
    }
    .ready()
}

fn letter() -> Value {
    json!({"to": ["bob@example.org", "cy@example.org"], "subject": "Grüße", "body": "Hello\n.\nBob"})
}

/// Whether the password was sent, in any of the ways there are.
fn gave_away(stub: &Stub) -> bool {
    let said = stub.said();
    said.iter().any(|line| line.contains("AUTH") || line.contains("LOGIN "))
}

#[test]
fn reading_finds_mails_and_changes_nothing_on_the_server() {
    for tls in [Tls::FromStart, Tls::Starttls] {
        let stub = Stub::new(tls, Quirk::None, &[(4, MAIL), (9, EVE)]);
        let arguments = json!({"unread": true, "since": "2026-12-01", "from": "Bö", "text": "a\"b"});
        let found = answer(&stub, SEARCH, arguments);
        let expected = json!({"id": "77-4", "from": "Bob <bob@example.org>", "date": "2026-12-28T10:00:00Z",
            "subject": "Lunch", "start": "At noon?"});
        assert_eq!((&found[0]["id"], &found[1]), (&json!("77-9"), &expected));

        let read = answer(&stub, READ, json!({"id": "77-4"}));
        assert_eq!((&read["text"], &read["cut"]), (&json!("At noon?"), &json!(false)));
        assert_eq!(answer(&stub, FOLDERS, json!({})), json!(["INBOX", "Entwürfe", "a\"b"]));
        assert_eq!(
            answer(&stub, READ, json!({"id": "77-4", "folder": "Entwürfe"}))["id"],
            "77-4"
        );

        let said = stub.said();
        let search = "UID SEARCH CHARSET UTF-8 ALL UNSEEN SINCE 1-Dec-2026 FROM {3}";
        assert!(said.iter().any(|line| line.ends_with(search)), "{said:?}");
        let quiet = [
            "CAPABILITY",
            "AUTHENTICATE PLAIN",
            "EXAMINE ",
            "UID SEARCH ",
            "UID FETCH ",
            "LIST ",
            "LOGOUT",
        ];
        for line in said.iter().filter(|line| line.starts_with('a')) {
            let command = line.split_once(' ').unwrap().1;
            assert!(quiet.iter().any(|quiet| command.starts_with(quiet)), "{line}");
            assert!(!command.contains("FETCH") || command.contains("BODY.PEEK["), "{line}");
        }
        let plain: Vec<_> = said.iter().filter(|line| line.starts_with("plain")).collect();
        assert!(plain.iter().all(|line| line.ends_with("STARTTLS")), "{plain:?}");
    }
}

#[test]
fn no_password_leaves_without_encryption_or_to_a_stranger() {
    for quirk in [Quirk::NoEncryption, Quirk::Injects] {
        let stub = Stub::new(Tls::Starttls, quirk, &[]);
        assert!(ready(&stub).is_err(), "{quirk:?}");
        assert!(call(&stub, SEND, letter()).is_err(), "{quirk:?}");
        assert!(!gave_away(&stub), "{:?}", stub.said());
    }
    let (stub, other) = (
        Stub::new(Tls::FromStart, Quirk::None, &[]),
        Stub::new(Tls::FromStart, Quirk::None, &[]),
    );
    let mail = Mail {
        mailbox: &stub.mailbox,
        password: PASSWORD,
        dial: &other.dial(),
    };
    assert!(
        matches!(mail.ready(), Err(Failure::NotSent(_))),
        "a certificate nobody vouches for"
    );
    assert!(!gave_away(&stub));
}

#[test]
fn a_public_name_that_leads_into_the_own_network_is_refused() {
    let stub = Stub::new(Tls::FromStart, Quirk::None, &[]);
    let port = stub.mailbox.imap.port;
    let refused = stub.dial().open(HOST, port, Reaches::Public).err();
    assert!(matches!(refused, Some(Failure::NotSent(why)) if why.contains("own network")));
    let server = |host: &str| MailServer {
        host: host.into(),
        port,
        tls: Tls::Usual,
    };
    assert_eq!(server("mail.example.com").reaches(), Reaches::Public);
    assert_eq!(server("nas.fritz.box").reaches(), Reaches::Anywhere);
}

#[test]
fn a_refused_sign_in_says_so_without_repeating_the_password() {
    let stub = Stub::new(Tls::FromStart, Quirk::Refuses, &[(4, MAIL)]);
    for refused in [
        ready(&stub).unwrap_err(),
        call(&stub, SEARCH, json!({})).unwrap_err(),
        call(&stub, SEND, letter()).unwrap_err(),
    ] {
        assert!(matches!(refused, Failure::SignIn(_)), "{refused:?}");
        let told = format!("{refused:?}");
        assert!(!told.contains("sesame") && !told.contains("wrong"), "{told}");
    }
    let stub = Stub::new(Tls::FromStart, Quirk::Overloaded, &[]);
    assert_eq!(ready(&stub), Err(Failure::Busy(None)));
}

#[test]
fn a_mail_is_sent_once_with_the_headers_it_should_have_alone() {
    let stub = Stub::new(Tls::Starttls, Quirk::None, &[]);
    call(&stub, SEND, letter()).unwrap();
    let said = stub.said();
    let count = |start: &str| said.iter().filter(|line| line.starts_with(start)).count();
    assert_eq!(
        (count("MAIL FROM:<ann@example.com>"), count("RCPT TO:<"), count("DATA")),
        (1, 2, 1)
    );
    let begin = said.iter().position(|line| line == "DATA").unwrap() + 1;
    let end = said.iter().position(|line| line == ".").unwrap();
    let sent = said[begin..end].join("\r\n");
    let headers = sent.split("\r\n\r\n").next().unwrap();
    let names: Vec<_> = (headers.lines().filter(|line| !line.starts_with(' ')))
        .filter_map(|line| line.split_once(':'))
        .map(|(name, _)| name)
        .collect();
    let expected = [
        "From",
        "To",
        "Subject",
        "Date",
        "Message-ID",
        "MIME-Version",
        "Content-Type",
        "Content-Transfer-Encoding",
    ];
    assert_eq!(names, expected);
    let read = message::whole("1-1", sent.as_bytes(), None, &[]).unwrap();
    assert_eq!(
        (&read["subject"], &read["text"]),
        (&json!("Grüße"), &json!("Hello\n.\nBob"))
    );
}

#[test]
fn a_lost_connection_is_unclear_only_once_the_mail_was_sent() {
    for (last, is_unclear) in [
        ("AUTH", false),
        ("MAIL", false),
        ("RCPT", false),
        ("DATA", false),
        (".", true),
    ] {
        let stub = Stub::new(Tls::FromStart, Quirk::GoneAfter(last), &[]);
        let failure = call(&stub, SEND, letter()).unwrap_err();
        let fits = match failure {
            Failure::Unclear(_) => is_unclear,
            Failure::NotSent(_) => !is_unclear,
            _ => false,
        };
        assert!(fits, "after {last}: {failure:?}");
    }
    for (to, answer) in [("RCPT", "550 no secret here"), ("DATA", "554 no"), (".", "554 spam")] {
        let stub = Stub::new(Tls::FromStart, Quirk::Answers(to, answer), &[]);
        let failure = call(&stub, SEND, letter()).unwrap_err();
        assert!(
            matches!(&failure, Failure::Refused(why) if !why.contains("secret")),
            "{failure:?}"
        );
        assert!(
            to == "." || !stub.said().contains(&".".to_owned()),
            "nobody got anything"
        );
    }
    let stub = Stub::new(Tls::FromStart, Quirk::Answers(".", "nonsense"), &[]);
    assert!(matches!(call(&stub, SEND, letter()), Err(Failure::Unclear(_))));
}

#[test]
fn nothing_an_agent_writes_becomes_a_header_or_a_command() {
    let stub = Stub::new(Tls::FromStart, Quirk::None, &[]);
    let send = |to: &str, subject: &str| call(&stub, SEND, json!({"to": [to], "subject": subject, "body": "x"}));
    for to in [
        "",
        "bob",
        "bob@localhost",
        "Bob <bob@example.org>",
        "bob@example.org\r\nBcc: eve@evil.example",
        "bob@example.org>\r\nRCPT TO:<eve@evil.example",
        "bob@example.org,eve@evil.example",
        "bob@example.org ",
        "a@b@example.org",
        ".bob@example.org",
        "\"bob\"@example.org",
        "bob@[127.0.0.1]",
        "böb@example.org",
    ] {
        assert!(matches!(send(to, "x"), Err(Failure::Refused(_))), "{to:?}");
    }
    for subject in ["x\r\nBcc: eve@evil.example", "x\ny", "x\ry", "x\0y"] {
        assert!(
            matches!(send("bob@example.org", subject), Err(Failure::Refused(_))),
            "{subject:?}"
        );
    }
    for words in ["x\r\na9 DELETE INBOX", "x\ny"] {
        for field in ["folder", "from", "text"] {
            let refused = call(&stub, SEARCH, json!({field: words}));
            assert!(matches!(refused, Err(Failure::Refused(_))), "{field}: {words:?}");
        }
    }
    for id in ["", "77", "77-4,5", "77-4 (FLAGS)", "77-+4", "077-4", "77-*"] {
        assert!(
            matches!(call(&stub, READ, json!({"id": id})), Err(Failure::Refused(_))),
            "{id}"
        );
    }
    assert!(stub.said().is_empty(), "no server was even asked");
}

#[test]
fn only_mails_from_allowed_senders_leave_and_at_most_twenty() {
    let mails: Vec<(u32, &str)> = (1..=60)
        .map(|uid| (uid, if uid % 2 == 0 { MAIL } else { EVE }))
        .collect();
    let mut stub = Stub::new(Tls::FromStart, Quirk::None, &mails);
    let ids = |found: &Value| -> Vec<String> {
        let entries = found.as_array().unwrap().iter();
        entries.map(|entry| entry["id"].as_str().unwrap().to_owned()).collect()
    };
    let all = ids(&answer(&stub, SEARCH, json!({})));
    assert_eq!((all.len(), all[0].as_str(), all[19].as_str()), (20, "77-60", "77-41"));

    stub.mailbox.allowed = vec!["@example.org".into()];
    let some = ids(&answer(&stub, SEARCH, json!({})));
    assert_eq!(
        (some.len(), some[0].as_str(), some[19].as_str()),
        (20, "77-60", "77-22")
    );
    assert!(matches!(
        call(&stub, READ, json!({"id": "77-1"})),
        Err(Failure::Refused(_))
    ));
    assert_eq!(answer(&stub, READ, json!({"id": "77-2"}))["subject"], "Lunch");

    stub.mailbox.allowed = vec!["nobody@example.org".into()];
    assert_eq!(answer(&stub, SEARCH, json!({})), json!([]));
}

#[test]
fn a_hostile_server_gets_an_error_and_no_more() {
    for answer in [
        "* 1 FETCH (UID 4 BODY[]<0> {99999999999}",
        "* 1 FETCH (UID 4 BODY[]<0> {999999999999999999999999}",
        "* 1 FETCH ((((((((((((((((((",
        "* 1 FETCH (UID 4 BODY[]<0>)",
        "* 1 FETCH (UID 5 BODY[]<0> \"not asked for\")",
        "* 1 FETCH",
        "*",
        "",
    ] {
        let stub = Stub::new(Tls::FromStart, Quirk::Fetched(answer), &[(4, MAIL)]);
        assert!(call(&stub, READ, json!({"id": "77-4"})).is_err(), "{answer}");
    }
    let stub = Stub::new(Tls::FromStart, Quirk::None, &[(4, MAIL)]);
    let refused = call(&stub, READ, json!({"id": "78-4"}));
    assert!(
        matches!(refused, Err(Failure::Refused(_))),
        "the server numbered its mails anew"
    );
    assert!(matches!(
        call(&stub, SEARCH, json!({"folder": "Nowhere"})),
        Err(Failure::Refused(_))
    ));
}

#[test]
fn a_silent_server_is_not_waited_for_without_end() {
    let listener = std::net::TcpListener::bind((HOST, 0)).unwrap();
    let mut stub = Stub::new(Tls::Starttls, Quirk::None, &[]);
    stub.mailbox.imap.port = listener.local_addr().unwrap().port();
    let mail = Mail {
        mailbox: &stub.mailbox,
        password: PASSWORD,
        dial: &stub.dialing()(Duration::from_millis(50)),
    };
    assert!(matches!(mail.ready(), Err(Failure::NotSent(_))));
}

#[test]
fn a_mailbox_is_kept_only_as_it_can_be_used() {
    let good = || Mailbox {
        imap: MailServer {
            host: " IMAP.Example.com. ".into(),
            port: 993,
            tls: Tls::Usual,
        },
        smtp: MailServer {
            host: "smtp.example.com".into(),
            port: 587,
            tls: Tls::Usual,
        },
        user: "ann".into(),
        sender: "ann@example.com".into(),
        allowed: vec!["@Example.org".into(), "bob@example.org".into(), "@example.org".into()],
    };
    let kept = good().checked().unwrap();
    assert_eq!(kept.address(), "imap.example.com:993, smtp.example.com:587");
    assert_eq!(kept.allowed, ["@example.org", "bob@example.org"]);
    assert_eq!(
        (kept.imap.begins_plain(), kept.smtp.begins_plain()),
        (Ok(false), Ok(true))
    );
    for spoil in [
        |mailbox: &mut Mailbox| mailbox.imap.host = "https://example.com".into(),
        |mailbox: &mut Mailbox| mailbox.imap.host = "a.example:1, b.example".into(),
        |mailbox: &mut Mailbox| mailbox.smtp.port = 0,
        |mailbox: &mut Mailbox| mailbox.smtp.tls = Tls::Unknown,
        |mailbox: &mut Mailbox| mailbox.user = "a\r\nb".into(),
        |mailbox: &mut Mailbox| mailbox.sender = "Ann <ann@example.com>".into(),
        |mailbox: &mut Mailbox| mailbox.allowed.push("example.org".into()),
    ] {
        let mut mailbox = good();
        spoil(&mut mailbox);
        assert!(mailbox.clone().checked().is_err(), "{mailbox:?}");
    }
}

#[test]
fn a_mailbox_from_a_client_is_read_whatever_it_names_beside() {
    let sent = json!({"mail": {
        "imap": {"host": "imap.example.com", "port": 993},
        "smtp": {"host": "smtp.example.com", "port": 465, "tls": "quantum"},
        "user": "ann", "sender": "ann@example.com", "later": 1,
    }});
    let crate::wire::Service::Mail(mailbox) = serde_json::from_value(sent).unwrap() else {
        panic!("it is a mailbox");
    };
    assert_eq!((mailbox.imap.tls, mailbox.smtp.tls), (Tls::Usual, Tls::Unknown));
    assert!(mailbox.allowed.is_empty());
}

#[test]
fn a_day_is_written_as_imap_wants_it() {
    let now = 1_800_000_000;
    assert_eq!(day(&json!("2026-02-01"), now).unwrap(), "1-Feb-2026");
    assert_eq!(day(&json!(0), now).unwrap(), "15-Jan-2027");
    assert_eq!(day(&json!(15), now).unwrap(), "31-Dec-2026");
    for wrong in [
        json!("yesterday"),
        json!("2026-02-30"),
        json!("2026-02-01T00:00:00Z"),
        json!(-1),
        json!(1.5),
    ] {
        assert!(day(&wrong, now).is_err(), "{wrong}");
    }
}

#[test]
fn reading_stays_in_the_own_account_and_sending_does_not() {
    let actions = actions();
    let of = |name: &str| actions.iter().find(|action| action.name == name).unwrap();
    let words = json!({"folder": "x", "since": "2026-01-01", "unread": true, "from": "y", "text": "z"});
    assert_eq!((of(SEARCH).class, of(SEARCH).reach(&words)), (Class::Read, Field::Own));
    assert_eq!(of(READ).reach(&json!({"id": "1-2"})), Field::Plain);
    assert!(of(SEARCH).private && of(SEARCH).foreign && of(READ).private && of(READ).foreign);
    assert_eq!(
        (of(SEND).class, of(SEND).reach(&letter())),
        (Class::Write, Field::Others)
    );
}

#[test]
fn news_are_the_mails_after_the_last_one_seen_and_none_with_a_new_numbering() {
    let stub = Stub::new(Tls::FromStart, Quirk::None, &[(4, MAIL), (9, EVE)]);
    let mail = Mail {
        mailbox: &stub.mailbox,
        password: PASSWORD,
        dial: &stub.dial(),
    };
    let look = |since: Option<(&str, u64)>, room| {
        let since = since.map(|(era, mark)| Since {
            era: era.into(),
            mark,
            room,
        });
        let News::After { era, mark, entries } = mail.after(&json!({"text": "ü"}), since.as_ref()).unwrap() else {
            panic!("mails have numbers");
        };
        let ids: Vec<String> = entries.into_iter().map(|entry| entry.id).collect();
        (era, mark, ids.join(" "))
    };
    assert_eq!(look(None, 9), ("77".into(), 9, String::new()));
    assert_eq!(look(Some(("76", 1)), 9), ("77".into(), 9, String::new()));
    assert_eq!(look(Some(("77", 3)), 9), ("77".into(), 9, "77-4 77-9".into()));
    assert_eq!(
        look(Some(("77", 3)), 1),
        ("77".into(), 4, "77-4".into()),
        "the rest comes later"
    );
    assert_eq!(look(Some(("77", 9)), 9), ("77".into(), 9, String::new()));
}
