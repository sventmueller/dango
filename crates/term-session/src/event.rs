//! What a terminal session reports to its owner.

use term_base::Ending;
pub use term_vt::scan::{Mark, Notification, Occasion, Progress, ProgressState, Urgency};
pub use term_vt::term::status::{Kind as StatusKind, Record, State as ProgramState, app_of};
pub use term_vt::{ShellReport, WorkingDirectory};

/// A change in a terminal session, delivered on the session's reader thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The screen changed. Sent once until the next `Session::snapshot`, however much output arrives meanwhile.
    Redraw,
    /// The program set the window title, or reset it with `None`; of several in one read of its output, the last.
    Title(Option<String>),
    /// The program rang the bell, once for all its bells in one read of its output.
    Bell,
    /// The program asked to put `text` on a clipboard (OSC 52); of several for one clipboard in one read of its
    /// output, the last, unless it also asked to read a clipboard in that read.
    ClipboardStore {
        /// Which clipboard.
        clipboard: Clipboard,
        /// What to put there.
        text: String,
    },
    /// The program asked to read a clipboard (OSC 52); only sent when the session allows it. The answer goes to
    /// `Session::answer_clipboard`.
    ClipboardLoad(Clipboard),
    /// What the shell integration and the scanner found in one read of the output, in order: prompts, input and
    /// commands (OSC 133), the working directory (OSC 7), server addresses, progress (OSC 9;4), notifications (OSC 9,
    /// OSC 777) and the shell's reports. Of prompts, inputs, directories and progress reports that follow each other
    /// with no command starting or ending between them, only the last of each comes.
    Marks(Vec<Mark>),
    /// A program asked for a notification (OSC 99).
    Notification(Notification),
    /// A program closed its notification with this identifier (OSC 99).
    NotificationClose(String),
    /// A program asked which of its notifications still show (OSC 99), its answer to carry this identifier.
    NotificationsAlive(String),
    /// The programs' status records changed (OSC 7501); all of them, the one updated last at the end.
    ProgramStatus(Vec<Record>),
    /// The program in the terminal ended.
    Exited(Ending),
}

/// One of the clipboards OSC 52 addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Clipboard {
    /// The general pasteboard.
    Clipboard,
    /// The X11 primary selection, which a Mac does not have; the app decides what to do with it.
    Selection,
}

/// `marks` without those a later one of the same kind makes moot: prompts, inputs, directories and progress reports
/// followed by another of their kind before a command starts or ends. What needs every mark, such as a command's exit
/// code, keeps them; output that repeats the others would otherwise reach the main thread whole.
pub(crate) fn net(marks: Vec<Mark>) -> Vec<Mark> {
    let mut later = [false; 4];
    let mut kept = Vec::with_capacity(marks.len());
    for mark in marks.into_iter().rev() {
        let kind = match &mark {
            Mark::Prompt => Some(0),
            Mark::Input => Some(1),
            Mark::WorkingDirectory(_) => Some(2),
            Mark::Progress(_) => Some(3),
            Mark::CommandStarted { .. } | Mark::CommandFinished { .. } => {
                later = [false; 4];
                None
            }
            Mark::DevServer(_) | Mark::Notification(_) | Mark::Shell(_) => None,
        };
        if kind.is_some_and(|kind| std::mem::replace(&mut later[kind], true)) {
            continue;
        }
        kept.push(mark);
    }
    kept.reverse();
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(path: &str) -> Mark {
        Mark::WorkingDirectory(WorkingDirectory {
            host: String::new(),
            path: path.into(),
        })
    }

    #[test]
    fn repeated_prompts_and_directories_come_once_and_every_command_with_its_end_stays() {
        let mut flood = Vec::new();
        for _ in 0..4096 {
            flood.extend([Mark::Prompt, Mark::Input]);
        }
        assert_eq!(net(flood), [Mark::Prompt, Mark::Input]);
        let started = |command: &str| Mark::CommandStarted {
            command: Some(command.into()),
        };
        let finished = |code: i32| Mark::CommandFinished { exit_code: Some(code) };
        let marks = vec![
            directory("/a"),
            Mark::Prompt,
            Mark::Input,
            directory("/b"),
            Mark::Prompt,
            Mark::Input,
            started("make"),
            Mark::Progress(None),
            Mark::Progress(None),
            finished(2),
            Mark::Prompt,
            Mark::DevServer("http://localhost:1/".into()),
            Mark::Prompt,
            started("ls"),
            finished(0),
        ];
        assert_eq!(
            net(marks),
            [
                directory("/b"),
                Mark::Prompt,
                Mark::Input,
                started("make"),
                Mark::Progress(None),
                finished(2),
                Mark::DevServer("http://localhost:1/".into()),
                Mark::Prompt,
                started("ls"),
                finished(0),
            ]
        );
    }
}
