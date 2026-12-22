//! The frames of an attached terminal (E496): one byte of kind, four of length, big-endian, then the payload.

use std::io::{self, Read, Write};

use serde::Deserialize;

/// The largest payload either side sends.
const MOST: usize = 1 << 20;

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
        #[derive(Deserialize)]
        struct Raw {
            front: serde_json::Value,
            #[serde(default)]
            password: bool,
        }
        let Ok(raw) = serde_json::from_slice::<Raw>(json) else {
            return Front::default();
        };
        let named = raw.front.as_object().and_then(|sorts| sorts.iter().next());
        Front {
            program: match named.map(|(sort, _)| sort.as_str()) {
                Some("agent") => Program::Agent,
                Some("shell") => Program::Shell,
                _ => Program::Other,
            },
            name: named.and_then(|(_, name)| name.as_str()).map(str::to_owned),
            password: raw.password,
        }
    }

    /// What runs by the name a [`ide_companion::TextTail`] gives, `None` while the shell waits.
    pub(super) fn of_running(running: Option<&str>) -> Front {
        const AGENTS: [&str; 5] = ["claude", "codex", "gemini", "antigravity", "opencode"];
        Front {
            program: match running {
                None => Program::Shell,
                Some(name) if AGENTS.contains(&name.to_lowercase().as_str()) => Program::Agent,
                Some(_) => Program::Other,
            },
            name: running.map(str::to_owned),
            password: false,
        }
    }
}

/// The next frame; `None` once the server hung up between two.
pub(super) fn read(from: &mut impl Read) -> io::Result<Option<Heard>> {
    let mut head = [0u8; 5];
    if from.read(&mut head[..1])? == 0 {
        return Ok(None);
    }
    from.read_exact(&mut head[1..])?;
    let [kind, length @ ..] = head;
    let length = usize::try_from(u32::from_be_bytes(length)).map_err(io::Error::other)?;
    if length > MOST {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a frame larger than any"));
    }
    let mut payload = vec![0u8; length];
    from.read_exact(&mut payload)?;
    Ok(Some(match (kind, payload.as_slice()) {
        (0, _) => Heard::Output(payload),
        (1, &[a, b, c, d]) => Heard::Size(u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d])),
        (2, json) => Heard::Front(Front::read(json)),
        (3, _) => Heard::Ended,
        _ => Heard::Other,
    }))
}

/// Sends `said`, a long input in as many frames as it takes.
pub(super) fn write(to: &mut impl Write, said: &Said) -> io::Result<()> {
    match said {
        Said::Input(bytes) => {
            for piece in bytes.chunks(MOST) {
                frame(to, 0, piece)?;
            }
        }
        Said::Size(columns, rows) => {
            let ([a, b], [c, d]) = (columns.to_be_bytes(), rows.to_be_bytes());
            frame(to, 1, &[a, b, c, d])?;
        }
        Said::Claim => frame(to, 2, &[])?,
        Said::Alive => frame(to, 3, &[])?,
    }
    to.flush()
}

fn frame(to: &mut impl Write, kind: u8, payload: &[u8]) -> io::Result<()> {
    let length = u32::try_from(payload.len()).map_err(io::Error::other)?;
    let mut whole = Vec::with_capacity(payload.len() + 5);
    whole.push(kind);
    whole.extend_from_slice(&length.to_be_bytes());
    whole.extend_from_slice(payload);
    to.write_all(&whole)
}
