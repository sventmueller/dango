//! Program status as Superlogical's Program Status Protocol, OSC 7501, specifies it (F222; revision 0.4,
//! `~/.cache/tapa-specs/osc7501/program-status.md`): a set of records, one per id, each replaced whole by a report,
//! with ids as paths whose `clear` takes the children along. A report that breaks a limit, does not decode or holds a
//! control character is discarded whole; nothing of it is ever written back. Showing the records is the owner's.

use super::{Event, Terminal};

/// The most records a terminal keeps; the one updated least recently goes first.
const MOST_RECORDS: usize = 256;
/// The longest sequence, `OSC` through `ST`, and so the longest body after `7501;`.
const MOST_BODY: usize = 4096 - 7;
const MOST_KEY: usize = 16;
const MOST_MSG_ENCODED: usize = 2732;
const MOST_MSG: usize = 2048;
const MOST_TITLE_ENCODED: usize = 256;
const MOST_TITLE: usize = 192;
const MOST_APP: usize = 32;
const MOST_ID: usize = 128;
const MOST_SEGMENT: usize = 32;
const MOST_LEVELS: usize = 8;
/// The answer to `?`: the states and kinds this terminal accepts.
const SUPPORTED: &str = "?:states=idle,working,done,blocked,error:kinds=permission,question,auth";

/// What a program reports of itself, or of one piece of its work under `id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The record's path, `build/test` a child of `build`; empty for the program's own, the root record.
    pub id: String,
    /// How it goes.
    pub state: State,
    /// What a blocked program waits for.
    pub kind: Option<Kind>,
    /// How far a working or blocked program is, in percent; none while it cannot say.
    pub progress: Option<u8>,
    /// Which program reports, such as `cargo`; a record without one takes its nearest ancestor's (`app`).
    pub app: Option<String>,
    /// A short label.
    pub title: Option<String>,
    /// One line of what it does, waits for or finished.
    pub msg: Option<String>,
}

/// How a program goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// At rest, waiting for the user's next instruction.
    Idle,
    /// Running.
    Working,
    /// Finished a piece of work the user has not looked at yet.
    Done,
    /// Cannot go on until the user does something.
    Blocked,
    /// Failed and stopped.
    Error,
}

/// What a blocked program waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Approval to do something.
    Permission,
    /// An answer the user has to type.
    Question,
    /// A login, token or credential.
    Auth,
}

/// A terminal's records, the one updated least recently first.
#[derive(Debug, Default)]
pub(super) struct Records {
    records: Vec<Record>,
}

/// The program of `record` among `records`: its own, or its nearest ancestor's.
pub fn app_of<'a>(records: &'a [Record], record: &'a Record) -> Option<&'a str> {
    {
        let mut id = record.id.as_str();
        loop {
            if let Some(app) = records
                .iter()
                .find(|known| known.id == id)
                .and_then(|known| known.app.as_deref())
            {
                return Some(app);
            }
            id = match id.rsplit_once('/') {
                Some((parent, _)) => parent,
                None if !id.is_empty() => "",
                None => return None,
            };
        }
    }
}

/// What a report asks for.
enum Report {
    Set(Record),
    /// Removes the record and those beneath it, or with none every record.
    Clear(Option<String>),
}

impl Terminal {
    /// OSC 7501 with its `body`: the detection query or a report.
    pub(super) fn program_status(&mut self, body: &str, bell: bool) {
        if body.trim() == "?" {
            let terminator = if bell { "\x07" } else { "\x1b\\" };
            self.reply(format!("\x1b]7501;{SUPPORTED}{terminator}"));
            return;
        }
        let Some(report) = report(body) else { return };
        let records = &mut self.records.records;
        match report {
            Report::Clear(None) => records.clear(),
            Report::Clear(Some(id)) => {
                let beneath = format!("{id}/");
                records.retain(|record| record.id != id && !record.id.starts_with(&beneath));
            }
            Report::Set(record) => {
                records.retain(|known| known.id != record.id);
                if records.len() >= MOST_RECORDS {
                    records.remove(0);
                }
                records.push(record);
            }
        }
        self.events.push(Event::ProgramStatus(self.records.records.clone()));
    }

    /// A new prompt: the records of programs that worked or waited go, as the shell took over again.
    pub(super) fn program_status_at_prompt(&mut self) {
        let before = self.records.records.len();
        self.records
            .records
            .retain(|record| !matches!(record.state, State::Working | State::Blocked));
        if self.records.records.len() != before {
            self.events.push(Event::ProgramStatus(self.records.records.clone()));
        }
    }

    /// A full reset removes every record.
    pub(super) fn program_status_reset(&mut self) {
        if !self.records.records.is_empty() {
            self.records.records.clear();
            self.events.push(Event::ProgramStatus(Vec::new()));
        }
    }
}

/// The report in `body`, or none where the protocol has it ignored or discarded.
fn report(body: &str) -> Option<Report> {
    if body.len() > MOST_BODY {
        return None;
    }
    let mut pairs: Vec<(&str, &str)> = Vec::new();
    for pair in body.split(':') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let key_ok = !key.is_empty() && key.len() <= MOST_KEY && key.bytes().all(|b| b.is_ascii_lowercase());
        let value_ok = value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b',' | b'+' | b'/' | b'=' | b'-'));
        if key_ok && value_ok {
            pairs.retain(|(known, _)| *known != key);
            pairs.push((key, value));
        }
    }
    let value = |key: &str| pairs.iter().find(|(known, _)| *known == key).map(|(_, value)| *value);
    let id = match value("id") {
        Some(id) => Some(valid_id(id)?.to_string()),
        None => None,
    };
    let state = match value("state")? {
        "idle" => State::Idle,
        "working" => State::Working,
        "done" => State::Done,
        "blocked" => State::Blocked,
        "error" => State::Error,
        "clear" => return Some(Report::Clear(id)),
        _ => return None,
    };
    let msg = text(value("msg"), MOST_MSG_ENCODED, MOST_MSG)?;
    let title = text(value("title"), MOST_TITLE_ENCODED, MOST_TITLE)?;
    let kind = match (state, value("kind")) {
        (State::Blocked, Some("permission")) => Some(Kind::Permission),
        (State::Blocked, Some("question")) => Some(Kind::Question),
        (State::Blocked, Some("auth")) => Some(Kind::Auth),
        _ => None,
    };
    let progress = value("progress")
        .filter(|_| matches!(state, State::Working | State::Blocked))
        .and_then(|progress| progress.parse::<u8>().ok())
        .filter(|progress| *progress <= 100);
    let app = value("app")
        .filter(|app| !app.is_empty() && app.len() <= MOST_APP && app.bytes().all(id_byte))
        .map(str::to_string);
    Some(Report::Set(Record {
        id: id.unwrap_or_default(),
        state,
        kind,
        progress,
        app,
        title,
        msg,
    }))
}

fn id_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'+' | b'-')
}

/// `id` if it is a path the protocol allows: at most `MOST_LEVELS` segments of 1 to `MOST_SEGMENT` characters.
fn valid_id(id: &str) -> Option<&str> {
    let segments: Vec<&str> = id.split('/').collect();
    let fine = id.len() <= MOST_ID
        && segments.len() <= MOST_LEVELS
        && segments
            .iter()
            .all(|segment| !segment.is_empty() && segment.len() <= MOST_SEGMENT && segment.bytes().all(id_byte));
    fine.then_some(id)
}

/// The base64 `encoded` text within its limits and without control characters: `Some(None)` where there is none,
/// `None` where the report has to be discarded.
fn text(encoded: Option<&str>, most_encoded: usize, most: usize) -> Option<Option<String>> {
    let Some(encoded) = encoded else {
        return Some(None);
    };
    if encoded.len() > most_encoded {
        return None;
    }
    let bytes = super::perform::base64(encoded.as_bytes())?;
    if bytes.len() > most {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    if text.chars().any(char::is_control) {
        return None;
    }
    Some(Some(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Size;

    fn terminal() -> Terminal {
        Terminal::new(Size { columns: 40, lines: 5 }, 0)
    }

    /// The records after `output`, as the last event gave them.
    fn records(terminal: &mut Terminal, output: &str) -> Option<Vec<Record>> {
        terminal.advance(output.as_bytes());
        terminal.take_events().into_iter().rev().find_map(|event| match event {
            Event::ProgramStatus(records) => Some(records),
            _ => None,
        })
    }

    #[test]
    fn the_specs_terraform_example_reads_as_a_blocked_record_with_its_message() {
        let mut terminal = terminal();
        // From the specification's opening example.
        let report = "\x1b]7501;state=blocked:kind=permission:app=terraform:msg=QXBwbHkgMyB0byBhZGQsIDEgdG8gY2hhbmdlLCAwIHRvIGRlc3Ryb3k/\x1b\\";
        let records = records(&mut terminal, report).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, "");
        assert_eq!(records[0].state, State::Blocked);
        assert_eq!(records[0].kind, Some(Kind::Permission));
        assert_eq!(records[0].app.as_deref(), Some("terraform"));
        assert_eq!(
            records[0].msg.as_deref(),
            Some("Apply 3 to add, 1 to change, 0 to destroy?")
        );
    }

    #[test]
    fn each_report_replaces_its_record_and_clear_takes_the_children_along() {
        let mut terminal = terminal();
        records(&mut terminal, "\x1b]7501;state=working:progress=40:app=cargo\x1b\\");
        records(&mut terminal, "\x1b]7501;state=working:id=build:progress=10\x1b\\");
        let after = records(
            &mut terminal,
            "\x1b]7501;state=blocked:id=build/test:kind=question\x1b\\",
        )
        .unwrap();
        assert_eq!(after.len(), 3);
        assert_eq!(
            app_of(&after, &after[2]),
            Some("cargo"),
            "a child takes its ancestor's app"
        );
        let replaced = records(&mut terminal, "\x1b]7501;state=done\x1b\\").unwrap();
        let root = replaced.iter().find(|record| record.id.is_empty()).unwrap();
        assert_eq!(
            (root.state, root.progress, root.app.as_deref()),
            (State::Done, None, None)
        );
        let cleared = records(&mut terminal, "\x1b]7501;state=clear:id=build\x1b\\").unwrap();
        assert_eq!(cleared.len(), 1);
        assert!(
            records(&mut terminal, "\x1b]7501;state=clear\x1b\\")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_report_that_breaks_a_rule_is_discarded_whole_and_bad_pairs_are_skipped() {
        let mut terminal = terminal();
        let discarded = [
            "\x1b]7501;state=sleeping\x1b\\",
            "\x1b]7501;progress=5\x1b\\",
            "\x1b]7501;state=idle:id=a//b\x1b\\",
            // Characters of the value set that base64 does not have.
            "\x1b]7501;state=idle:msg=a.b\x1b\\",
            // "a\tb": a control character.
            "\x1b]7501;state=idle:msg=YQli\x1b\\",
        ];
        for report in discarded {
            assert_eq!(records(&mut terminal, report), None, "{report:?}");
        }
        let kept = records(
            &mut terminal,
            "\x1b]7501; state = working :progress=101:kind=auth:msg=!!!:app=n o:x\x1b\\",
        )
        .unwrap();
        assert_eq!(
            (
                kept[0].state,
                kept[0].progress,
                kept[0].kind,
                kept[0].app.clone(),
                kept[0].msg.clone()
            ),
            (State::Working, None, None, None, None),
            "a pair outside the value set is skipped, the report kept"
        );
    }

    #[test]
    fn the_query_is_answered_with_the_requests_terminator_and_a_prompt_drops_working_records() {
        let mut terminal = terminal();
        terminal.advance(b"\x1b]7501;?\x07");
        assert_eq!(
            terminal.take_events(),
            vec![Event::Reply(format!("\x1b]7501;{SUPPORTED}\x07").into_bytes())]
        );
        records(
            &mut terminal,
            "\x1b]7501;state=working:id=a\x1b\\\x1b]7501;state=done:id=b\x1b\\",
        );
        let after_prompt = records(&mut terminal, "\x1b]133;A\x1b\\").unwrap();
        assert_eq!(
            after_prompt.iter().map(|record| record.id.as_str()).collect::<Vec<_>>(),
            vec!["b"]
        );
    }
}
