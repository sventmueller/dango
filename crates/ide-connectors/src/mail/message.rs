//! Mails as text: what agents get of one that came, and how one that goes out is written.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mail_parser::{DateTime, Message, MessageParser};
use serde_json::{Value, json};

use super::Enclosed;

/// How many characters of a mail stand in a list, and how many a mail that is read has at most.
const START: usize = 1000;
const WHOLE: usize = 50_000;
/// How long a header may be that an agent gets, and how many recipients and attachments it sees.
const HEADER: usize = 500;
const NAMED: usize = 50;

/// The bytes of an encoded word that keep the line it stands in within 76 characters (RFC 2047, § 2).
const WORD: usize = 39;

/// `raw` as a mail, within bounds that a hostile one cannot stretch.
fn parsed(raw: &[u8]) -> Option<Message<'_>> {
    MessageParser::default()
        .max_depth(16)
        .max_parts(1000)
        .max_encoded_nesting(1)
        .max_headers(10_000)
        .max_header_values(20_000)
        .parse(raw)
}

/// Whether every sender the mail `raw` names is among `allowed`, or that list is empty. A mail says itself who sent it,
/// so this proves nothing.
pub(super) fn is_allowed(raw: &[u8], allowed: &[String]) -> bool {
    allowed.is_empty() || parsed(raw).is_some_and(|mail| names_only(&mail, allowed))
}

fn names_only(mail: &Message<'_>, allowed: &[String]) -> bool {
    let mut senders = (mail.all_from().flat_map(|from| from.mailboxes())).peekable();
    let is_named = |address: &str| {
        let address = address.to_lowercase();
        let domain = address.rfind('@').and_then(|at| address.get(at..));
        (allowed.iter()).any(|allowed| *allowed == address || domain == Some(allowed.as_str()))
    };
    senders.peek().is_some() && senders.all(|sender| sender.address().is_some_and(is_named))
}

/// The mail `raw` as an entry of a list; none where its sender is not `allowed`.
pub(super) fn entry(id: &str, raw: &[u8], allowed: &[String]) -> Option<Value> {
    let mail = parsed(raw).unwrap_or_default();
    if !allowed.is_empty() && !names_only(&mail, allowed) {
        return None;
    }
    Some(json!({
        "id": id,
        "from": sender(&mail),
        "date": date(&mail),
        "subject": subject(&mail),
        "start": text(&mail, START).0,
    }))
}

/// The mail `raw` to be read, of which the server has `size` bytes; none where its sender is not `allowed`.
pub(super) fn whole(id: &str, raw: &[u8], size: Option<u32>, allowed: &[String]) -> Option<Value> {
    let mail = parsed(raw).unwrap_or_default();
    if !allowed.is_empty() && !names_only(&mail, allowed) {
        return None;
    }
    let (text, is_cut) = text(&mail, WHOLE);
    let is_part = size.is_some_and(|size| usize::try_from(size).is_ok_and(|size| size > raw.len()));
    let attachments = mail.attachments().take(NAMED).map(|part| {
        let kind = part.content_type().map(|kind| {
            let of = kind.subtype().map(|of| format!("/{of}")).unwrap_or_default();
            plain(&format!("{}{of}", kind.ctype()), HEADER)
        });
        json!({
            "name": part.attachment_name().map(|name| plain(name, HEADER)),
            "type": kind,
            "size": part.decoded_len(),
        })
    });
    let to = (mail.to().into_iter().flat_map(|to| to.mailboxes()))
        .filter_map(|to| to.address())
        .take(NAMED);
    Some(json!({
        "id": id,
        "from": sender(&mail),
        "to": to.map(|to| plain(to, HEADER)).collect::<Vec<_>>(),
        "date": date(&mail),
        "subject": subject(&mail),
        "text": text,
        "cut": is_cut || is_part,
        "attachments": attachments.collect::<Vec<_>>(),
    }))
}

fn sender(mail: &Message<'_>) -> String {
    let senders = mail.all_from().flat_map(|from| from.mailboxes()).take(NAMED);
    let named = senders.map(|sender| match (sender.name(), sender.address()) {
        (Some(name), Some(address)) => format!("{name} <{address}>"),
        (None, Some(address)) => address.to_owned(),
        (name, None) => format!("{} <no valid address>", name.unwrap_or_default()),
    });
    line(&named.collect::<Vec<_>>().join(", "))
}

fn subject(mail: &Message<'_>) -> String {
    line(mail.subject().unwrap_or_default())
}

fn date(mail: &Message<'_>) -> Option<String> {
    mail.date().filter(DateTime::is_valid).map(|date| date.to_rfc3339())
}

/// The mail's text of at most `most` characters, and whether there is more.
fn text(mail: &Message<'_>, most: usize) -> (String, bool) {
    let mut whole = String::new();
    for body in mail.text_bodies() {
        if !whole.is_empty() {
            whole.push('\n');
        }
        whole.push_str(&body);
        // A character has up to four bytes.
        if whole.len() > most.saturating_mul(4) {
            break;
        }
    }
    let shown = plain(whole.trim(), most);
    let is_cut = plain(whole.trim(), most.saturating_add(1)).len() > shown.len();
    (shown, is_cut)
}

fn line(text: &str) -> String {
    plain(&text.replace(['\n', '\t'], " "), HEADER)
}

/// The first `most` characters of `text` without those that steer a terminal or turn the direction of writing.
pub(crate) fn plain(text: &str, most: usize) -> String {
    let steers = |letter: char| {
        (letter.is_control() && !matches!(letter, '\n' | '\t'))
            || matches!(letter, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    text.chars().filter(|letter| !steers(*letter)).take(most).collect()
}

/// A mail that goes out.
pub(super) struct Letter<'a> {
    pub(super) sender: &'a str,
    pub(super) recipients: &'a [String],
    /// Without any control character.
    pub(super) subject: &'a str,
    pub(super) body: &'a str,
    pub(super) files: &'a [Enclosed],
    /// The first part of its id.
    pub(super) mark: &'a str,
    /// In seconds since 1970.
    pub(super) at: i64,
}

impl Letter<'_> {
    /// The mail as it is sent, whose text in Base64 has no line that is too long or begins with a dot.
    pub(super) fn written(&self) -> String {
        let body = self
            .body
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\n', "\r\n");
        let body = lines(body.as_bytes());
        let domain = self.sender.rsplit('@').next().unwrap_or_default();
        let headers = [
            format!("From: <{}>", self.sender),
            format!("To: <{}>", self.recipients.join(">,\r\n <")),
            format!("Subject: {}", encoded(self.subject)),
            format!("Date: {}", DateTime::from_timestamp(self.at).to_rfc822()),
            format!("Message-ID: <{}@{domain}>", self.mark),
            "MIME-Version: 1.0".to_owned(),
        ];
        let text =
            format!("Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{body}");
        let headers = headers.join("\r\n");
        if self.files.is_empty() {
            return format!("{headers}\r\n{text}");
        }
        // Base64 has no underscore, so the line between two parts stands in none of them.
        let between = format!("part_{}", self.mark);
        let mut mail = format!(
            "{headers}\r\nContent-Type: multipart/mixed; boundary=\"{between}\"\r\n\r\n--{between}\r\n{text}\r\n"
        );
        for file in self.files {
            let name = parameter(&file.name);
            // Nothing tells the kind of a file for sure, and a wrong one would have a program open it.
            let part = format!(
                "--{between}\r\nContent-Type: application/octet-stream\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment;\r\n filename*=UTF-8''{name}\r\n\r\n{}\r\n",
                lines(&file.content)
            );
            mail.push_str(&part);
        }
        mail.push_str(&format!("--{between}--\r\n"));
        mail
    }
}

/// `content` in Base64, in lines short enough for a mail.
fn lines(content: &[u8]) -> String {
    let encoded = STANDARD.encode(content);
    let mut written = String::with_capacity(encoded.len() + encoded.len() / 38 + 2);
    let mut rest = encoded.as_str();
    while let Some((line, more)) = rest.split_at_checked(76) {
        written.push_str(line);
        written.push_str("\r\n");
        rest = more;
    }
    written + rest
}

/// `name` as RFC 2231 writes it in a parameter, with nothing in it that ends its line.
fn parameter(name: &str) -> String {
    let mut written = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._".contains(&byte) {
            written.push(char::from(byte));
        } else {
            written.push_str(&format!("%{byte:02X}"));
        }
    }
    written
}

/// `subject` as a header holds it, in encoded words where it is not plain or too long for one line.
fn encoded(subject: &str) -> String {
    let is_plain = |letter: char| letter == ' ' || letter.is_ascii_graphic();
    if subject.chars().all(is_plain) && subject.len() <= 200 && !subject.contains("=?") {
        return subject.to_owned();
    }
    let mut words = vec![String::new()];
    for letter in subject.chars() {
        if words.last().is_some_and(|word| word.len() + letter.len_utf8() > WORD) {
            words.push(String::new());
        }
        if let Some(word) = words.last_mut() {
            word.push(letter);
        }
    }
    let words = words
        .iter()
        .map(|word| format!("=?UTF-8?B?{}?=", STANDARD.encode(word)));
    words.collect::<Vec<_>>().join("\r\n ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letter(subject: &str, body: &str) -> String {
        let recipients = ["b@example.org".to_owned(), "c@example.org".to_owned()];
        Letter {
            sender: "a@example.com",
            recipients: &recipients,
            subject,
            body,
            files: &[],
            mark: "mark",
            at: 1_800_000_000,
        }
        .written()
    }

    #[test]
    fn what_is_written_reads_the_same_and_has_no_line_that_ends_it() {
        let subject = "Grüße ".repeat(30);
        let body = format!(".\r\n.\n..\r{}", "ä".repeat(3000));
        let written = letter(subject.trim(), &body);
        assert!(written.is_ascii());
        assert!(
            written
                .split("\r\n")
                .all(|line| line.len() <= 78 && !line.starts_with('.'))
        );
        assert!(!written.replace("\r\n", "").contains(['\r', '\n']));
        let read = parsed(written.as_bytes()).unwrap();
        assert_eq!(read.subject(), Some(subject.trim()));
        assert_eq!(read.to().unwrap().mailboxes().count(), 2);
        assert!(read.date().unwrap().is_valid());
        let text = read.body_text(0).unwrap().replace("\r\n", "\n");
        assert_eq!(text, body.replace("\r\n", "\n").replace('\r', "\n"));
    }

    #[test]
    fn a_file_goes_along_whole_and_its_name_adds_no_header() {
        let content: Vec<u8> = (0..=255).cycle().take(5000).collect();
        let files = [Enclosed {
            name: "Grüße\r\nBcc: x@example.org \"a\".pdf".into(),
            content: content.clone(),
        }];
        let recipients = ["b@example.org".to_owned()];
        let written = Letter {
            sender: "a@example.com",
            recipients: &recipients,
            subject: "x",
            body: "See the file.",
            files: &files,
            mark: "mark",
            at: 1_800_000_000,
        }
        .written();
        assert!(!written.contains("Bcc:") && written.split("\r\n").all(|line| !line.starts_with('.')));
        let read = parsed(written.as_bytes()).unwrap();
        assert_eq!(read.body_text(0).unwrap(), "See the file.");
        let plain = STANDARD.encode(&content);
        assert_eq!(read.attachments().count(), 1);
        assert!(written.replace("\r\n", "").contains(&plain));
    }

    #[test]
    fn a_plain_subject_stays_as_it_is_and_one_like_an_encoded_word_does_not() {
        assert!(letter("Hello", "x").contains("\r\nSubject: Hello\r\n"));
        assert!(!letter("=?UTF-8?B?eA==?=", "x").contains("Subject: =?UTF-8?B?eA==?="));
    }

    #[test]
    fn only_a_mail_that_names_allowed_senders_alone_passes() {
        let allowed = ["ann@example.com".to_owned(), "@example.org".to_owned()];
        let passes = |headers: &str| is_allowed(format!("{headers}\r\n\r\nx").as_bytes(), &allowed);
        assert!(passes("From: Ann <Ann@Example.com>"));
        assert!(passes("From: anyone@example.org"));
        for other in [
            "From: eve@example.com",
            "From: \"ann@example.com\" <eve@evil.example>",
            "From: eve@sub.example.org",
            "From: eve@evil-example.org",
            "From: ann@example.com, eve@evil.example",
            "From: ann@example.com\r\nFrom: eve@evil.example",
            "From: nobody",
            "Sender: ann@example.com",
            "Subject: x",
        ] {
            assert!(!passes(other), "{other}");
        }
        assert!(is_allowed(b"From: eve@evil.example\r\n\r\n", &[]));
    }

    #[test]
    fn a_mail_is_told_as_text_with_its_attachments_by_name_alone() {
        let raw = "From: Ann <ann@example.com>\r\nTo: me@example.com\r\nSubject: =?utf-8?q?Gr=C3=BC=C3=9Fe?=\r\n\
                   Date: Mon, 28 Dec 2026 10:00:00 +0100\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n\
                   --b\r\nContent-Type: text/html\r\n\r\n<p>Hello \x1b[31m\u{202e}<b>you</b></p>\r\n\
                   --b\r\nContent-Type: application/pdf; name=\"a.pdf\"\r\nContent-Disposition: attachment\r\n\
                   Content-Transfer-Encoding: base64\r\n\r\nc2VjcmV0\r\n--b--\r\n";
        let read = whole("1-2", raw.as_bytes(), None, &[]).unwrap();
        assert_eq!(read["subject"], "Grüße");
        assert_eq!(read["date"], "2026-12-28T10:00:00+01:00");
        let text = read["text"].as_str().unwrap();
        assert!(
            text.contains("Hello") && !text.contains(['\x1b', '\u{202e}', '<']),
            "{text}"
        );
        let expected = json!([{"name": "a.pdf", "type": "application/pdf", "size": 6}]);
        assert_eq!((&read["attachments"], &read["cut"]), (&expected, &json!(false)));
        assert!(!read.to_string().contains("c2VjcmV0"));
        assert_eq!(whole("1-2", raw.as_bytes(), Some(9_999_999), &[]).unwrap()["cut"], true);
    }

    #[test]
    fn a_hostile_mail_neither_ends_the_program_nor_grows() {
        let nested = (0..300).fold(String::new(), |mail, level| {
            format!("{mail}Content-Type: multipart/mixed; boundary=b{level}\r\n\r\n--b{level}\r\n")
        });
        let long = format!("Subject: {}\r\n\r\n{}", "s".repeat(100_000), "t".repeat(200_000));
        let mails: [&[u8]; 9] = [
            b"",
            b"\r\n",
            b"\0\0\0",
            b"From:\r\nDate: 99 Foo 99999 99:99:99 +9999\r\nSubject: =?x?B?!!!?= =?utf-8?q?=ZZ=?=\r\n\r\n",
            b"Content-Type: text/plain; charset=utf-7\r\nContent-Transfer-Encoding: base64\r\n\r\n=====",
            b"Content-Type: multipart/mixed; boundary=\"\"\r\n\r\n--\r\n--\r\n----",
            b"From: \xff\xfe <\xff@\xff>\r\n\r\n\xff\xfe\xfd",
            nested.as_bytes(),
            long.as_bytes(),
        ];
        for mail in mails {
            let listed = entry("1-2", mail, &[]).unwrap().to_string();
            let read = whole("1-2", mail, None, &[]).unwrap().to_string();
            assert!(
                listed.len() < 10_000 && read.len() < 70_000,
                "{} and {}",
                listed.len(),
                read.len()
            );
        }
        assert_eq!(whole("1-2", long.as_bytes(), None, &[]).unwrap()["cut"], true);
    }
}
