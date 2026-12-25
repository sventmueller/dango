//! The input field's state without AppKit (E7): when it shows, what Return sends, the history it steps through.
//! It shows only between OSC 133 B and C, as the shell waits for a command; never in a full-screen program; and not
//! after the shell asked for more of a command line it took (PS2, heredoc), until the next prompt.

use std::time::Duration;

/// Where the shell is, from its marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Phase {
    /// No mark came yet: the shell has no integration, and the field stays away.
    #[default]
    Unknown,
    /// The prompt is being drawn (A).
    Prompt(Typing),
    /// The shell waits for input (B).
    Input(Typing),
    /// A command runs (C); `raw` where its line was typed in the terminal, which holds until the next prompt.
    Running { raw: bool },
}

/// How the command line of a prompt comes to the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Typing {
    /// From the field.
    #[default]
    Field,
    /// Return was sent as the `Return`-th and the shell has not started the command yet.
    Sent(Return),
    /// From the terminal: the shell asked for more after Return, or the user chose so.
    Raw,
}

/// Counts the lines sent, so that the wait of an earlier one says nothing about a later one.
pub(crate) type Return = u64;

/// How long after Return the shell has to start the command before the field takes it for a continuation.
pub(crate) const CONTINUATION_WAIT: Duration = Duration::from_millis(400);

/// The most entries the field's own history keeps.
const MOST_HISTORY: usize = 10_000;

/// The field of one session.
#[derive(Debug, Default)]
pub(crate) struct Field {
    /// The user wants the field in this session.
    pub(crate) enabled: bool,
    phase: Phase,
    /// The program shows the alternate screen.
    pub(crate) full_screen: bool,
    returns: Return,
    history: Vec<String>,
    /// Where ↑ and ↓ are in the history, counted from the newest; none while editing a draft.
    cursor: Option<usize>,
    /// What the user typed before stepping into the history.
    draft: String,
    /// Vim's mode and copy while the setting asks for Vim keys (F95).
    pub(crate) vim: super::vim::FieldVim,
}

impl Field {
    /// A field that is on or off for a new session, as the settings say.
    pub(crate) fn new(enabled: bool) -> Field {
        Field {
            enabled,
            ..Field::default()
        }
    }

    /// Whether the field shows now.
    pub(crate) fn visible(&self) -> bool {
        self.enabled && !self.full_screen && matches!(self.phase, Phase::Input(Typing::Field | Typing::Sent(_)))
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether the command line is typed in the terminal, until the next prompt.
    pub(crate) fn is_raw(&self) -> bool {
        matches!(
            self.phase,
            Phase::Prompt(Typing::Raw) | Phase::Input(Typing::Raw) | Phase::Running { raw: true }
        )
    }

    pub(crate) fn prompt(&mut self) {
        self.phase = Phase::Prompt(Typing::Field);
    }

    pub(crate) fn input(&mut self) {
        self.phase = Phase::Input(match self.phase {
            Phase::Prompt(typing) | Phase::Input(typing) => typing,
            Phase::Running { raw: true } => Typing::Raw,
            Phase::Running { raw: false } | Phase::Unknown => Typing::Field,
        });
    }

    pub(crate) fn command_started(&mut self) {
        self.phase = Phase::Running { raw: self.is_raw() };
    }

    /// The user types in the terminal until the next prompt.
    pub(crate) fn type_raw(&mut self) {
        self.phase = match self.phase {
            Phase::Unknown => Phase::Unknown,
            Phase::Prompt(_) => Phase::Prompt(Typing::Raw),
            Phase::Input(_) => Phase::Input(Typing::Raw),
            Phase::Running { .. } => Phase::Running { raw: true },
        };
    }

    /// The bytes Return sends for `text`: one bracketed paste where the shell asked for it, then CR. The text goes
    /// into the history.
    pub(crate) fn submit(&mut self, text: &str, bracketed: bool) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(text.len() + 13);
        if bracketed && !text.is_empty() {
            bytes.extend_from_slice(b"\x1b[200~");
            bytes.extend_from_slice(text.replace("\x1b[201~", "").as_bytes());
            bytes.extend_from_slice(b"\x1b[201~");
        } else {
            bytes.extend_from_slice(text.replace('\n', "\r").as_bytes());
        }
        bytes.push(b'\r');
        let line = text.trim();
        if !line.is_empty() && self.history.last().map(String::as_str) != Some(line) {
            if self.history.len() >= MOST_HISTORY {
                self.history.remove(0);
            }
            self.history.push(line.to_string());
        }
        self.cursor = None;
        self.draft.clear();
        self.vim.reset();
        self.returns += 1;
        if let Phase::Prompt(typing) | Phase::Input(typing) = &mut self.phase
            && *typing != Typing::Raw
        {
            *typing = Typing::Sent(self.returns);
        }
        bytes
    }

    /// The number of the line sent last.
    pub(crate) fn last_return(&self) -> Return {
        self.returns
    }

    /// The line sent as `sent` started no command in time: the shell wants more, which the user types raw.
    pub(crate) fn continuation_timed_out(&mut self, sent: Return) {
        match self.phase {
            Phase::Input(Typing::Sent(last)) if last == sent => self.phase = Phase::Input(Typing::Raw),
            Phase::Prompt(Typing::Sent(last)) if last == sent => self.phase = Phase::Prompt(Typing::Field),
            Phase::Unknown | Phase::Prompt(_) | Phase::Input(_) | Phase::Running { .. } => {}
        }
    }

    /// The entry ↑ shows, older than the one shown; `current` is the field's text, kept as the draft.
    pub(crate) fn older(&mut self, current: &str) -> Option<String> {
        let next = match self.cursor {
            None => {
                self.draft = current.to_string();
                0
            }
            Some(at) => at + 1,
        };
        let entry = self.history.iter().rev().nth(next)?.clone();
        self.cursor = Some(next);
        Some(entry)
    }

    /// The entry ↓ shows, newer than the one shown; past the newest, the draft.
    pub(crate) fn newer(&mut self) -> Option<String> {
        match self.cursor? {
            0 => {
                self.cursor = None;
                Some(std::mem::take(&mut self.draft))
            }
            at => {
                self.cursor = Some(at - 1);
                self.history.iter().rev().nth(at - 1).cloned()
            }
        }
    }

    /// The newest entry older than the one shown that holds `needle`, as ⌃R finds it.
    pub(crate) fn search(&mut self, needle: &str) -> Option<String> {
        let start = self.cursor.map_or(0, |at| at + 1);
        let (index, entry) = self
            .history
            .iter()
            .rev()
            .enumerate()
            .skip(start)
            .find(|(_, entry)| entry.contains(needle))?;
        self.cursor = Some(index);
        Some(entry.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_shows_only_while_the_shell_waits_for_input() {
        let mut field = Field {
            enabled: true,
            ..Field::default()
        };
        assert!(!field.visible(), "no integration, no field");
        field.prompt();
        assert!(!field.visible());
        field.input();
        assert!(field.visible());
        field.full_screen = true;
        assert!(!field.visible());
        field.full_screen = false;
        field.command_started();
        assert!(!field.visible());
    }

    #[test]
    fn return_sends_one_bracketed_paste_and_a_continuation_turns_raw_until_the_prompt() {
        let mut field = Field {
            enabled: true,
            ..Field::default()
        };
        field.prompt();
        field.input();
        assert_eq!(
            field.submit("echo a\necho b", true),
            b"\x1b[200~echo a\necho b\x1b[201~\r"
        );
        assert_eq!(field.submit("ls", false), b"ls\r");
        field.continuation_timed_out(field.last_return());
        assert!(!field.visible(), "the shell asked for more");
        field.prompt();
        field.input();
        assert!(field.visible());
    }

    fn at_input() -> Field {
        let mut field = Field::new(true);
        field.prompt();
        field.input();
        field
    }

    #[test]
    fn a_command_that_starts_in_time_is_no_continuation() {
        let mut field = at_input();
        field.submit("ls", false);
        assert!(field.visible(), "the field stays until the shell answers");
        field.command_started();
        field.continuation_timed_out(field.last_return());
        assert!(!field.is_raw());
        field.prompt();
        field.input();
        assert!(field.visible());
    }

    #[test]
    fn the_wait_of_an_earlier_line_says_nothing_about_the_next() {
        let mut field = at_input();
        field.submit("ls", false);
        let first = field.last_return();
        field.command_started();
        field.prompt();
        field.input();
        field.submit("pwd", false);
        field.continuation_timed_out(first);
        assert!(field.visible(), "the second one's wait still runs");
        field.continuation_timed_out(field.last_return());
        assert!(field.is_raw());
    }

    #[test]
    fn raw_typing_lasts_through_the_command_until_the_next_prompt() {
        let mut field = at_input();
        field.type_raw();
        assert!(field.is_raw() && !field.visible());
        field.command_started();
        assert!(field.is_raw());
        field.input();
        assert!(field.is_raw(), "input without a prompt goes on as it was");
        field.prompt();
        assert!(!field.is_raw());
    }

    #[test]
    fn raw_typing_chosen_after_return_stays_when_the_wait_is_over() {
        let mut field = at_input();
        field.submit("cat <<E", false);
        field.type_raw();
        field.continuation_timed_out(field.last_return());
        assert!(field.is_raw());
    }

    #[test]
    fn what_was_sent_or_chosen_while_the_prompt_is_drawn_holds_for_its_input() {
        let mut field = Field::new(true);
        field.prompt();
        field.submit("cat <<E", false);
        field.input();
        field.continuation_timed_out(field.last_return());
        assert!(field.is_raw());
        field.prompt();
        field.type_raw();
        field.input();
        assert!(field.is_raw());
        field.prompt();
        field.submit("ls", false);
        field.continuation_timed_out(field.last_return());
        field.input();
        assert!(field.visible(), "the wait was over before the shell asked for input");
    }

    #[test]
    fn history_steps_back_and_forth_and_keeps_the_draft() {
        let mut field = Field::default();
        field.submit("git status", true);
        field.submit("cargo test", true);
        field.submit("git log", true);
        assert_eq!(field.older("gi").as_deref(), Some("git log"));
        assert_eq!(field.older("").as_deref(), Some("cargo test"));
        assert_eq!(field.newer().as_deref(), Some("git log"));
        assert_eq!(field.newer().as_deref(), Some("gi"));
        assert_eq!(field.newer(), None);
        assert_eq!(field.search("git").as_deref(), Some("git log"));
        assert_eq!(field.search("git").as_deref(), Some("git status"));
        assert_eq!(field.search("git"), None);
    }
}
