//! Sending one mail over SMTP (RFC 5321). What a server says is told by its number alone, as its words may repeat what
//! was sent.

use std::io::{Read, Write};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_net::Reaches;

use super::line::{Dial, Line, Secured};
use super::{Account, before_sign_in, lost};
use crate::mcp::{Challenge, Failure};

/// How long a line and how many lines of one answer may be.
const LONGEST: usize = 4096;
const LINES: usize = 200;

/// The name a client gives that has no public one (RFC 5321, § 4.1.3), which tells nothing of this machine.
const HELLO: &str = "EHLO [127.0.0.1]";

pub(super) struct Session {
    line: Line<Secured>,
}

/// Whether the server at `account` lets the user in, with the connection that is then open.
pub(super) fn open(account: &Account<'_>, dial: &Dial, reaches: Reaches) -> Result<Session, Failure> {
    let host = account.server.host.as_str();
    let signed_in = || {
        let mut plain = dial.open(host, account.server.port, reaches)?;
        let line = if account.server.begins_plain()? {
            expect(reply(&mut plain)?.code, 2, "the connection")?;
            expect(ask(&mut plain, HELLO)?.code, 2, "the greeting")?;
            if ask(&mut plain, "STARTTLS")?.code != 220 {
                return Err(Failure::Refused(format!("{host} offers no encryption")));
            }
            plain.secure(dial, host)?
        } else {
            let mut line = plain.secure(dial, host)?;
            expect(reply(&mut line)?.code, 2, "the connection")?;
            line
        };
        let mut session = Session { line };
        session.sign_in(account.user, account.password)?;
        Ok(session)
    };
    signed_in().map_err(before_sign_in)
}

impl Session {
    fn sign_in(&mut self, user: &str, password: &str) -> Result<(), Failure> {
        let greeted = ask(&mut self.line, HELLO)?;
        expect(greeted.code, 2, "the greeting")?;
        let ways: Vec<&str> = (greeted.lines.iter())
            .filter_map(|line| line.strip_prefix("AUTH"))
            .flat_map(str::split_ascii_whitespace)
            .collect();
        let code = if ways.contains(&"PLAIN") {
            let both = STANDARD.encode(format!("\0{user}\0{password}"));
            ask(&mut self.line, &format!("AUTH PLAIN {both}"))?.code
        } else if ways.contains(&"LOGIN") {
            let mut code = ask(&mut self.line, "AUTH LOGIN")?.code;
            for text in [user, password] {
                if code == 334 {
                    code = ask(&mut self.line, &STANDARD.encode(text))?.code;
                }
            }
            code
        } else {
            let why = "the mail server for sending offers no way to sign in with a password";
            return Err(Failure::Refused(why.into()));
        };
        match code {
            235 => Ok(()),
            400..500 => Err(Failure::Busy(None)),
            530..600 => Err(Failure::SignIn(Challenge::default())),
            code => expect(code, 2, "the sign-in"),
        }
    }

    /// Sends `mail`, whose lines end in CRLF and never begin with a dot.
    pub(super) fn send(mut self, sender: &str, recipients: &[String], mail: &str) -> Result<(), Failure> {
        self.announce(sender, recipients).map_err(before_sign_in)?;
        // From here on the server may have taken the mail, whatever becomes of the connection.
        let unclear = |failure| match failure {
            Failure::Unclear(why) | Failure::Malformed(why) => Failure::Unclear(why),
            other => other,
        };
        let sent = self.line.write(format!("{mail}\r\n.\r\n").as_bytes());
        sent.map_err(|error| lost(&error))?;
        let code = reply(&mut self.line).map_err(unclear)?.code;
        match code {
            200..300 | 400..600 => expect(code, 2, "the mail")?,
            _ => return Err(Failure::Unclear(format!("the mail server answered {code}"))),
        }
        self.end();
        Ok(())
    }

    fn announce(&mut self, sender: &str, recipients: &[String]) -> Result<(), Failure> {
        expect(
            ask(&mut self.line, &format!("MAIL FROM:<{sender}>"))?.code,
            2,
            "the sender",
        )?;
        for recipient in recipients {
            let code = ask(&mut self.line, &format!("RCPT TO:<{recipient}>"))?.code;
            expect(code, 2, &format!("the recipient {recipient}, so nobody got the mail"))?;
        }
        expect(ask(&mut self.line, "DATA")?.code, 3, "the mail")
    }

    /// Takes leave, which nothing depends on any more.
    pub(super) fn end(mut self) {
        if let Err(failure) = ask(&mut self.line, "QUIT") {
            super::left_badly(&failure);
        }
    }
}

struct Reply {
    code: u16,
    /// What stands behind the number, in capitals.
    lines: Vec<String>,
}

fn expect(code: u16, hundreds: u16, what: &str) -> Result<(), Failure> {
    if code / 100 == hundreds {
        return Ok(());
    }
    Err(Failure::Refused(format!("the mail server answered {code} to {what}")))
}

/// Sends `command`, which must hold no line break.
fn ask<S: Read + Write>(line: &mut Line<S>, command: &str) -> Result<Reply, Failure> {
    if command.contains(['\r', '\n']) {
        return Err(Failure::Refused("a line break in a command".into()));
    }
    let sent = line.write(format!("{command}\r\n").as_bytes());
    sent.map_err(|error| lost(&error))?;
    reply(line)
}

fn reply<S: Read + Write>(line: &mut Line<S>) -> Result<Reply, Failure> {
    let malformed = || Failure::Malformed("the mail server does not speak SMTP".into());
    let mut lines = Vec::new();
    while lines.len() < LINES {
        let mut read = Vec::new();
        line.line(&mut read, LONGEST).map_err(|error| lost(&error))?;
        let text = String::from_utf8_lossy(&read).trim_end().to_ascii_uppercase();
        let (code, rest) = text.split_at_checked(3).ok_or_else(malformed)?;
        let code = code.parse::<u16>().ok().filter(|code| (200..600).contains(code));
        let code = code.ok_or_else(malformed)?;
        let goes_on = rest.starts_with('-');
        lines.push(rest.trim_start_matches(['-', ' ']).to_owned());
        if !goes_on {
            return Ok(Reply { code, lines });
        }
    }
    Err(malformed())
}
