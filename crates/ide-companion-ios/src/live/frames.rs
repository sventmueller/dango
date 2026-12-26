//! What the live view hears and says over the framed stream of an attached terminal.

use std::io::{self, Read, Write};

use ide_wire_types::TerminalFront;
use ide_wire_types::frames::{self, InFront};

/// What the server sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Heard {
    Output(Vec<u8>),
    /// The terminal's size in columns and rows, whoever set it.
    Size(u16, u16),
    Front(Front),
    Ended,
    /// A kind this app does not know.
    Other,
}

/// What the app sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Said {
    Input(Vec<u8>),
    /// The size this view has room for.
    Size(u16, u16),
    /// Has the terminal take this view's size without input.
    Claim,
    Alive,
}

/// The sort of program in front, which chooses the bar's keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Program {
    Agent,
    Shell,
    #[default]
    Other,
}

/// What runs in front of the terminal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Front {
    pub(super) program: Program,
    pub(super) name: Option<String>,
    /// It reads a password, so nothing typed is kept.
    pub(super) password: bool,
}

impl Front {
    fn read(json: &[u8]) -> Front {
        let Ok(InFront { front, password }) = serde_json::from_slice(json) else {
            // The keys for any program serve one that a server of another version describes in another way.
            return Front::default();
        };
        Front {
            program: match front {
                TerminalFront::Agent(_) => Program::Agent,
                TerminalFront::Shell(_) => Program::Shell,
                TerminalFront::Remote(_) | TerminalFront::Other(_) | TerminalFront::Unknown => Program::Other,
            },
            name: front.name().map(str::to_owned),
            password,
        }
    }

    /// What runs by the name a [`ide_companion::TextTail`] gives, `None` while the shell waits.
    pub(super) fn of_running(running: Option<&str>) -> Front {
        const AGENTS: [&str; 6] = ["claude", "codex", "gemini", "antigravity", "agy", "opencode"];
        // A Mac gives the whole command.
        let program = running
            .and_then(|command| command.split_whitespace().next()?.rsplit('/').next())
            .map(str::to_lowercase)
            .filter(|program| AGENTS.contains(&program.as_str()));
        Front {
            program: match (running, &program) {
                (None, _) => Program::Shell,
                (_, Some(_)) => Program::Agent,
                _ => Program::Other,
            },
            name: program.or_else(|| running.map(str::to_owned)),
            password: false,
        }
    }

    /// The command to show: the whole one the list named, `listed`, else the program's name; `None` for an agent and
    /// while the shell waits, whatever the list still says.
    pub(super) fn command<'a>(&'a self, listed: Option<&'a str>) -> Option<&'a str> {
        match self.program {
            Program::Agent | Program::Shell => None,
            Program::Other => listed.or(self.name.as_deref()),
        }
    }
}

/// The next frame; `None` once the server hung up between two.
pub(super) fn read(from: &mut impl Read) -> io::Result<Option<Heard>> {
    let Some((kind, payload)) = frames::read(from)? else {
        return Ok(None);
    };
    Ok(Some(match kind {
        frames::OUTPUT => Heard::Output(payload),
        frames::SIZE => frames::size_of(&payload).map_or(Heard::Other, |(columns, rows)| Heard::Size(columns, rows)),
        frames::FRONT => Heard::Front(Front::read(&payload)),
        frames::ENDED => Heard::Ended,
        _ => Heard::Other,
    }))
}

/// Sends `said`, a long input in as many frames as it takes.
pub(super) fn write(to: &mut impl Write, said: &Said) -> io::Result<()> {
    to.write_all(&match said {
        Said::Input(bytes) => frames::frames(frames::INPUT, bytes),
        Said::Size(columns, rows) => frames::frames(frames::OWN_SIZE, &frames::of_size((*columns, *rows))),
        Said::Claim => frames::frames(frames::TAKE_SIZE, &[]),
        Said::Alive => frames::frames(frames::ALIVE, &[]),
    })?;
    to.flush()
}
