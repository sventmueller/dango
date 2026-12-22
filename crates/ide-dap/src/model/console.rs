//! A debug console: what the program and the adapter wrote, the expressions the user evaluated with their answers, and
//! whether its session is over, after which it only shows its history (Review C18).

use crate::persisted::{ConsoleKind, ConsoleLine};

/// How many lines a console keeps; the oldest go first.
pub(crate) const LIMIT: usize = 5_000;
/// How far a console may go past its limit before its oldest lines go, together, so a program that writes fast does
/// not move every line kept for each line it writes.
const SLACK: usize = 500;
/// The longest unfinished escape sequence kept for the next output; a longer one is no sequence a terminal would end.
const OPEN_LIMIT: usize = 4_096;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// The debug console of a session: its output and the expressions evaluated in it.
pub struct Console {
    lines: Vec<ConsoleLine>,
    /// Whether its session ended, or it came back after a restart; it takes no more input then.
    pub finished: bool,
    /// The expressions evaluated, for ↑ and ↓ in the input field.
    asked: Vec<String>,
    /// How many of its oldest lines went beyond the limit so far.
    dropped: usize,
    /// The start of an escape sequence the last output and error output ended in, which the next one completes.
    open: [String; 2],
    /// Who wrote the last line, which only the same writer continues.
    writer: Writer,
}

/// Who wrote a line of output, so the program's text and the adapter's messages do not run into each other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Writer {
    #[default]
    Program,
    Adapter,
}

impl Console {
    /// A console that shows `history` and takes no input, as one that comes back after a restart.
    pub fn finished(history: Vec<ConsoleLine>) -> Console {
        let mut console = Console {
            lines: history,
            finished: true,
            ..Console::default()
        };
        console.trim();
        console
    }

    /// What it shows.
    pub fn lines(&self) -> &[ConsoleLine] {
        &self.lines
    }

    /// How many of its oldest lines went beyond the limit so far; with it a view tells which lines it shows are gone.
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Adds `text` of `kind`; output that does not end its line continues on the last line of the same kind. The
    /// program's colours and other terminal escape sequences go, as the console colours a line by its kind.
    pub fn push(&mut self, kind: ConsoleKind, text: &str) {
        self.add(kind, text, Writer::Program);
    }

    /// Adds a message of the debug adapter, which neither continues nor is continued by what the program writes.
    pub fn push_message(&mut self, text: &str) {
        self.add(ConsoleKind::Output, text, Writer::Adapter);
    }

    fn add(&mut self, kind: ConsoleKind, text: &str, writer: Writer) {
        let text = match kind {
            ConsoleKind::Output => self.plain(0, text),
            ConsoleKind::Error => self.plain(1, text),
            _ => text.to_string(),
        };
        if text.is_empty() {
            return;
        }
        let same = std::mem::replace(&mut self.writer, writer) == writer;
        match self.lines.last_mut() {
            Some(last) if same && last.kind == kind && kind == ConsoleKind::Output && !last.text.ends_with('\n') => {
                last.text.push_str(&text);
            }
            _ => self.lines.push(ConsoleLine { kind, text }),
        }
        self.trim();
    }

    /// `text` of the stream in `slot` without escape sequences, completing the one it last ended in.
    fn plain(&mut self, slot: usize, text: &str) -> String {
        let joined = std::mem::take(&mut self.open[slot]) + text;
        let (clean, open) = without_escapes(&joined);
        if open.len() <= OPEN_LIMIT {
            self.open[slot] = open.to_string();
        }
        clean
    }

    /// Takes the expression the user typed; `None` when there is nothing to evaluate or the console is finished.
    pub fn ask(&mut self, expression: &str) -> Option<String> {
        let expression = expression.trim();
        if expression.is_empty() || self.finished {
            return None;
        }
        self.push(ConsoleKind::Input, expression);
        if self.asked.last().is_none_or(|last| last != expression) {
            self.asked.push(expression.to_string());
        }
        Some(expression.to_string())
    }

    /// The expression asked `back` steps ago, for ↑.
    pub fn asked(&self, back: usize) -> Option<&str> {
        let index = self.asked.len().checked_sub(back.checked_add(1)?)?;
        self.asked.get(index).map(String::as_str)
    }

    /// Ends the console with `note`, such as the program's exit code.
    pub fn finish(&mut self, note: &str) {
        if !self.finished {
            self.push(ConsoleKind::Note, note);
            self.finished = true;
        }
    }

    /// The whole text, each line on its own line.
    #[cfg(test)]
    pub(crate) fn text(&self) -> String {
        let mut text = String::new();
        for line in &self.lines {
            text.push_str(&line.text);
            if !line.text.ends_with('\n') {
                text.push('\n');
            }
        }
        text
    }

    fn trim(&mut self) {
        if self.lines.len() > LIMIT + SLACK {
            let gone = self.lines.len() - LIMIT;
            self.lines.drain(..gone);
            self.dropped += gone;
        }
    }
}

/// `text` without terminal escape sequences, and the unfinished one it ends in.
fn without_escapes(text: &str) -> (String, &str) {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\u{1b}') {
        out.push_str(&rest[..at]);
        match escape_len(&rest.as_bytes()[at..]) {
            Some(len) => rest = &rest[at + len..],
            None => return (out, &rest[at..]),
        }
    }
    out.push_str(rest);
    (out, "")
}

/// The length of the escape sequence `bytes` starts with, after ECMA-48: CSI, the string sequences ended by ST or BEL,
/// and the two- and three-byte ones such as the charset choice `ESC ( B`; `None` while it is unfinished.
fn escape_len(bytes: &[u8]) -> Option<usize> {
    match *bytes.get(1)? {
        b'[' => {
            let body = &bytes[2..];
            let end = body.iter().position(|b| !(0x20..=0x3f).contains(b))?;
            Some(if (0x40..=0x7e).contains(&body[end]) {
                end + 3
            } else {
                end + 2
            })
        }
        b']' | b'P' | b'X' | b'^' | b'_' => {
            let body = &bytes[2..];
            body.iter().enumerate().find_map(|(i, &b)| match b {
                0x07 => Some(i + 3),
                0x1b if body.get(i + 1) == Some(&b'\\') => Some(i + 4),
                _ => None,
            })
        }
        _ => {
            let intermediates = bytes[1..].iter().take_while(|b| (0x20..=0x2f).contains(*b)).count();
            match bytes.get(1 + intermediates)? {
                0x30..=0x7e => Some(intermediates + 2),
                _ => Some(1),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_continues_its_line_and_evaluations_stand_apart() {
        let mut console = Console::default();
        console.push(ConsoleKind::Output, "count: ");
        console.push(ConsoleKind::Output, "3\n");
        console.push(ConsoleKind::Output, "done\n");
        assert_eq!(console.ask(" n + 1 "), Some("n + 1".into()));
        console.push(ConsoleKind::Result, "4");
        assert_eq!(console.lines().len(), 4);
        assert_eq!(console.text(), "count: 3\ndone\nn + 1\n4\n");
        assert_eq!(console.ask("   "), None);
    }

    #[test]
    fn the_adapters_messages_and_the_programs_output_do_not_run_into_each_other() {
        let mut console = Console::default();
        console.push_message("warning: no plugin for the language \"rust\".");
        console.push(ConsoleKind::Output, "Hello, Ada!\n");
        console.push(ConsoleKind::Output, "Name: ");
        console.push_message("Process 42 exited with status = 0\n");
        console.push_message("one");
        console.push_message(" message\n");
        let texts: Vec<&str> = console.lines().iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "warning: no plugin for the language \"rust\".",
                "Hello, Ada!\n",
                "Name: ",
                "Process 42 exited with status = 0\n",
                "one message\n"
            ]
        );
    }

    #[test]
    fn the_programs_colours_and_other_escapes_go() {
        let mut console = Console::default();
        console.push(
            ConsoleKind::Output,
            "test tests::greets ... \u{1b}[32mok\u{1b}(B\u{1b}[m\n",
        );
        console.push(
            ConsoleKind::Output,
            "\u{1b}]8;;https://example.org\u{7}link\u{1b}]8;;\u{1b}\\\n",
        );
        console.push(ConsoleKind::Output, "\u{1b}7a\u{1b}\nb\u{1b}[?25l\n");
        console.push(ConsoleKind::Result, "\u{1b}[1mvalue");
        let texts: Vec<&str> = console.lines().iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            texts,
            ["test tests::greets ... ok\n", "link\n", "a\nb\n", "\u{1b}[1mvalue"],
            "an evaluated value is shown as the adapter gave it"
        );
    }

    #[test]
    fn an_escape_split_across_outputs_is_completed_per_stream() {
        let mut console = Console::default();
        console.push(ConsoleKind::Output, "x\u{1b}[3");
        console.push(ConsoleKind::Error, "e\u{1b}[31");
        console.push(ConsoleKind::Error, "m!\n");
        console.push(ConsoleKind::Output, "2mz\n");
        let texts: Vec<&str> = console.lines().iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["x", "e", "!\n", "z\n"]);
        console.push(ConsoleKind::Output, &format!("\u{1b}]{}", "t".repeat(OPEN_LIMIT)));
        console.push(ConsoleKind::Output, "after\n");
        assert_eq!(
            console.lines().last().unwrap().text,
            "after\n",
            "a string that never ends is dropped"
        );
    }

    #[test]
    fn up_goes_back_through_what_was_asked() {
        let mut console = Console::default();
        console.ask("a");
        console.ask("b");
        console.ask("b");
        assert_eq!(console.asked(0), Some("b"));
        assert_eq!(console.asked(1), Some("a"));
        assert_eq!(console.asked(2), None);
    }

    #[test]
    fn a_finished_console_only_shows() {
        let mut console = Console::default();
        console.push(ConsoleKind::Output, "hi\n");
        console.finish("Beendet");
        console.finish("again");
        assert!(console.finished);
        assert_eq!(console.ask("n"), None);
        assert_eq!(console.lines().last().map(|l| l.kind), Some(ConsoleKind::Note));
        let back = Console::finished(console.lines().to_vec());
        assert!(back.finished);
        assert_eq!(back.text(), console.text());
    }

    #[test]
    fn the_oldest_lines_go_together_beyond_the_limit() {
        let mut console = Console::default();
        for n in 0..=LIMIT + SLACK {
            console.push(ConsoleKind::Error, &format!("{n}"));
        }
        assert_eq!(console.lines().len(), LIMIT);
        assert_eq!(console.lines()[0].text, (SLACK + 1).to_string());
        assert_eq!(console.dropped(), SLACK + 1);
        console.push(ConsoleKind::Error, "more");
        assert_eq!((console.lines().len(), console.dropped()), (LIMIT + 1, SLACK + 1));
        let back = Console::finished(
            console
                .lines()
                .iter()
                .cloned()
                .chain(console.lines().iter().cloned())
                .collect(),
        );
        assert_eq!((back.lines().len(), back.dropped()), (LIMIT, LIMIT + 2));
    }
}
