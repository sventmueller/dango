//! What an agent reads of the debugger without asking an adapter.

use std::path::Path;

use ide_dap::persisted::{Breakpoint, ConsoleKind, ConsoleLine};
use objc2::DefinedClass;

use super::{Asked, top};
use crate::model::breakpoints::Look;
use crate::model::session::{Phase, Session};
use crate::panel::DebugPanel;

/// The most characters of a console an answer holds.
const CONSOLE: usize = 20_000;

/// A place as compilers write it, `line` from 0.
pub(super) fn place(path: &Path, line: usize, asked: &Asked) -> String {
    format!("{}:{}", (asked.shown)(path), line + 1)
}

fn phase(phase: &Phase) -> String {
    match phase {
        Phase::Starting => "is being started".to_owned(),
        Phase::Running => "runs".to_owned(),
        Phase::Paused { thread, reason } => format!("stopped in thread {thread} ({reason})"),
        Phase::Ended { code, problem } => {
            let code = code.map_or_else(String::new, |code| format!(" with code {code}"));
            let problem = (problem.as_deref()).map_or_else(String::new, |problem| format!(": {problem}"));
            format!("has ended{code}{problem}")
        }
    }
}

fn line(session: &Session) -> String {
    let waits = if session.waiting {
        "; its start waits, perhaps for the user to let macOS debug programs"
    } else {
        ""
    };
    format!(
        "Session {} \"{}\" {}{waits}",
        session.id,
        session.name,
        phase(&session.phase)
    )
}

/// One line about the session `id`.
pub(super) fn session(panel: &DebugPanel, id: u64) -> String {
    panel
        .read()
        .session(id)
        .map_or_else(|| "The session has ended.".to_owned(), line)
}

fn breakpoint(breakpoint: &Breakpoint, look: Option<Look>, why: Option<&str>, asked: &Asked) -> String {
    let mut told = place(&breakpoint.path, breakpoint.line, asked);
    let details = [
        ("if", &breakpoint.condition),
        ("hits", &breakpoint.hit_condition),
        ("logs", &breakpoint.log_message),
    ];
    for (name, value) in details {
        if let Some(value) = value {
            told.push_str(&format!(" {name} {value}"));
        }
    }
    if look == Some(Look::Disabled) {
        told.push_str(" (off)");
    }
    if look == Some(Look::Unverified) {
        told.push_str(&format!(" (could not be set: {})", why.unwrap_or("no code there")));
    }
    if breakpoint.by_agent {
        told.push_str(" [by an agent]");
    }
    told
}

fn list(title: &str, lines: Vec<String>, none: &str) -> String {
    if lines.is_empty() {
        none.to_owned()
    } else {
        format!("{title}:\n{}", lines.join("\n"))
    }
}

fn configurations(panel: &DebugPanel) -> String {
    let configurations = &panel.ivars().configurations;
    let entries = configurations.entries.borrow();
    let lines = entries.iter().map(|entry| match &entry.config {
        Ok(_) => entry.name.clone(),
        Err(why) => format!("{} (cannot be used: {why})", entry.name),
    });
    let lines = lines.collect();
    match configurations.problem.borrow().as_deref() {
        Some(problem) => format!("The launch configurations cannot be read: {problem}"),
        None => list("Launch configurations", lines, "No launch configurations."),
    }
}

pub(super) fn no_configuration(panel: &DebugPanel, name: &str) -> String {
    format!("There is no launch configuration \"{name}\". {}", configurations(panel))
}

/// Every session, breakpoint and launch configuration.
pub(super) fn overview(panel: &DebugPanel, asked: &Asked) -> String {
    let model = panel.read();
    let owner = |id: u64| match panel.ivars().agents.owner(top(panel, id)) {
        Some(agent) if agent == asked.agent => "yours",
        Some(_) => "another agent's",
        None => "the user's",
    };
    let sessions = (model.sessions.iter())
        .map(|session| format!("{} — {}", line(session), owner(session.id)))
        .collect();
    let breakpoints = (model.breakpoints.all().iter())
        .map(|set| {
            let look = model.breakpoints.look(&set.path, set.line);
            let check = model.breakpoints.check(&set.path, set.line);
            breakpoint(set, look, check.and_then(|check| check.message.as_deref()), asked)
        })
        .collect();
    let parts = [
        list("Sessions", sessions, "No debug session."),
        list("Breakpoints", breakpoints, "No breakpoints."),
        configurations(panel),
    ];
    parts.join("\n\n")
}

fn tail(lines: &[ConsoleLine], most: usize) -> String {
    let from = lines.len().saturating_sub(most);
    let mut text = String::new();
    for line in &lines[from..] {
        let mark = match line.kind {
            ConsoleKind::Input => "> ",
            ConsoleKind::Result => "= ",
            ConsoleKind::Error => "! ",
            ConsoleKind::Output | ConsoleKind::Note => "",
        };
        text.push_str(mark);
        text.push_str(line.text.trim_end_matches('\n'));
        text.push('\n');
    }
    match text.char_indices().rev().nth(CONSOLE) {
        Some((cut, _)) => format!("…{}", &text[cut..]),
        None => text,
    }
}

/// The last `most` lines of the console of session `id`, with a title.
pub(super) fn console(panel: &DebugPanel, id: u64, most: usize) -> String {
    let lines = panel
        .console_for(id)
        .map(|console| tail(&console.lines(), most))
        .unwrap_or_default();
    if lines.is_empty() {
        String::new()
    } else {
        format!("\n\nThe end of its console:\n{lines}")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::model::session::Origin;

    fn asked() -> Asked {
        Asked {
            agent: "a".into(),
            within: Duration::ZERO,
            shown: Arc::new(|path| path.display().to_string()),
            taken_back: Arc::new(|| false),
        }
    }

    #[test]
    fn a_session_says_how_it_stands() {
        let mut session = Session::new(3, "app", Origin::Launched);
        session.waiting = true;
        assert!(line(&session).starts_with("Session 3 \"app\" is being started; its start waits"));
        session.waiting = false;
        session.phase = Phase::Ended {
            code: Some(101),
            problem: Some("crashed".into()),
        };
        assert_eq!(line(&session), "Session 3 \"app\" has ended with code 101: crashed");
    }

    #[test]
    fn a_breakpoint_is_told_with_its_line_from_one_and_what_became_of_it() {
        let set = Breakpoint {
            condition: Some("n > 1".into()),
            by_agent: true,
            ..Breakpoint::new("/p/a.rs", 4)
        };
        assert_eq!(
            breakpoint(&set, Some(Look::Unverified), Some("no line"), &asked()),
            "/p/a.rs:5 if n > 1 (could not be set: no line) [by an agent]"
        );
    }

    #[test]
    fn only_the_end_of_a_console_is_told() {
        let line = |kind, text: &str| ConsoleLine {
            kind,
            text: text.into(),
        };
        let lines = [
            line(ConsoleKind::Output, "one\n"),
            line(ConsoleKind::Input, "n"),
            line(ConsoleKind::Result, "4"),
        ];
        assert_eq!(tail(&lines, 2), "> n\n= 4\n");
        assert_eq!(tail(&lines, 0), "");
        let long = [line(ConsoleKind::Output, &"ä".repeat(CONSOLE * 2))];
        assert_eq!(tail(&long, 9).chars().count(), CONSOLE + 2);
    }
}
