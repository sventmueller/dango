//! A run's output read as it grows: each line once, so a poll parses only what came since the last one, and names
//! the reports that changed since then.

use std::path::{Path, PathBuf};

use crate::changes::Changes;
use crate::{Report, Tool, bun, cargo, go, js, nextest, pytest};

#[derive(Debug)]
enum Parser {
    Cargo(cargo::Lines),
    Nextest(nextest::Lines),
    Go(go::Lines),
    Pytest(pytest::Lines),
    Js(js::Lines),
    Bun(bun::Lines),
}

/// What a run of a tool printed so far, or wrote to its results file, read line by line.
#[derive(Debug)]
pub struct Reading {
    tool: Tool,
    root: PathBuf,
    parser: Parser,
    /// The start of a line whose end has not come yet.
    rest: String,
    out: Vec<Report>,
    changes: Changes,
    unread: Option<String>,
}

impl Reading {
    /// The reading of a run of `tool` in the project at `root`, before anything came; Go's reads `go.mod`.
    pub fn new(tool: Tool, root: &Path) -> Reading {
        let parser = match tool {
            Tool::Cargo => Parser::Cargo(cargo::Lines::default()),
            Tool::Nextest => Parser::Nextest(nextest::Lines::default()),
            Tool::Go => Parser::Go(go::Lines::new(root)),
            Tool::Pytest => Parser::Pytest(pytest::Lines::default()),
            Tool::Vitest | Tool::Jest => Parser::Js(js::Lines::default()),
            Tool::Bun => Parser::Bun(bun::Lines::default()),
        };
        Reading {
            tool,
            root: root.to_path_buf(),
            parser,
            rest: String::new(),
            out: Vec::new(),
            changes: Changes::default(),
            unread: None,
        }
    }

    /// Why the first event that did not read as one did not; the reports then miss what it said.
    pub fn unread(&self) -> Option<&str> {
        self.unread.as_deref()
    }

    /// Takes `text`, which follows what came before.
    pub fn feed(&mut self, text: &str) {
        // The start held back has no line break, so only the new text needs looking at, however long a line grows.
        let Some(end) = text.rfind('\n') else {
            self.rest.push_str(text);
            return;
        };
        let mut complete = std::mem::take(&mut self.rest);
        complete.push_str(&text[..=end]);
        self.rest.push_str(&text[end + 1..]);
        for line in complete.lines() {
            if let Err(error) = self.line(line) {
                self.unread.get_or_insert_with(|| error.to_string());
            }
        }
    }

    /// The text ended: a last line without a line break counts too.
    pub fn end(&mut self) {
        let rest = std::mem::take(&mut self.rest);
        // A run that was stopped may leave half an event behind.
        if !rest.is_empty()
            && let Err(error) = self.line(&rest)
            && !error.is_eof()
        {
            self.unread.get_or_insert_with(|| error.to_string());
        }
    }

    /// Takes one whole line; an error where it looks like an event of the tool's and does not read as one.
    fn line(&mut self, line: &str) -> Result<(), serde_json::Error> {
        let (root, out, changes) = (&self.root, &mut self.out, &mut self.changes);
        match &mut self.parser {
            Parser::Cargo(lines) => lines.line(root, line, out, changes),
            Parser::Nextest(lines) => lines.line(root, line, out, changes),
            Parser::Go(lines) => {
                if let Some(event) = crate::event(line)? {
                    lines.event(root, event, out, changes);
                }
            }
            Parser::Pytest(lines) => {
                if let Some(event) = crate::event(line)? {
                    lines.event(root, event, out, changes);
                }
            }
            Parser::Js(lines) => {
                if let Some(event) = crate::event(line)? {
                    lines.event(event, out, changes);
                }
            }
            Parser::Bun(lines) => lines.line(root, line, out, changes),
        }
        Ok(())
    }

    fn shown(&self, report: &Report) -> Report {
        match self.tool {
            Tool::Go => go::shown(report),
            _ => report.clone(),
        }
    }

    /// The reports that changed since the last call, each with its place among [`Reading::reports`].
    pub fn changed(&mut self) -> Vec<(usize, Report)> {
        self.changes
            .take()
            .into_iter()
            .map(|index| (index, self.shown(&self.out[index])))
            .collect()
    }

    /// Every report so far, in the order the tests first appeared.
    pub(crate) fn reports(&self) -> Vec<Report> {
        self.out.iter().map(|r| self.shown(r)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_start_of_an_unfinished_line_waits() {
        let mut reading = Reading::new(Tool::Cargo, Path::new("/tmp/project"));
        reading.feed("running ");
        reading.feed("2 tests");
        assert_eq!(reading.rest, "running 2 tests");
        reading.feed("\ntest a ... ok\ntest b");
        assert_eq!(reading.rest, "test b");
        reading.feed(" ... ok\n");
        assert_eq!(reading.rest, "");
        reading.feed("x");
        reading.end();
        assert_eq!(reading.rest, "");
    }

    #[test]
    fn an_event_that_does_not_read_is_kept_as_the_reason_and_the_others_count() {
        let mut reading = Reading::new(Tool::Pytest, Path::new("/tmp/project"));
        reading.feed("{\"event\":\"finished\",\"id\":\"test_a.py::test_a\",\"outcome\":\"passed\"}\n");
        reading.feed("plain text\n");
        assert_eq!(reading.unread(), None);
        reading.feed("{\"event\":\"finished\",\"outcome\":\"passed\"}\n");
        assert!(
            reading.unread().is_some_and(|why| why.contains("id")),
            "{:?}",
            reading.unread()
        );
        assert_eq!(reading.reports().len(), 1);
    }

    #[test]
    fn half_an_event_at_the_end_of_a_stopped_run_is_no_failure() {
        let mut reading = Reading::new(Tool::Go, Path::new("/tmp/project"));
        reading.feed("{\"Action\":\"run\",\"Pack");
        reading.end();
        assert_eq!(reading.unread(), None);
    }
}
