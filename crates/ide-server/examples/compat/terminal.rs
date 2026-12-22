//! A terminal the server holds, seen through a connection of its own.

use std::io::{BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use ide_wire::{Call, Incoming, Message, Reply, TerminalProgram, TerminalSpec, refusal};

use crate::WAIT;
use crate::script::{Failed, Script, Step, after, settled, until};

/// The id of the call that opens it.
const ONCE: &str = "terminal-1";

const PROGRAM: &str = "echo early; while read line; do echo got-$line; done";

/// Opens the terminal, asking twice under one id; its number.
pub(crate) fn open(script: &Script) -> Step<u64> {
    let spec = TerminalSpec {
        program: TerminalProgram::Command {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), PROGRAM.into()],
        },
        cwd: script.folder.clone(),
        columns: 80,
        rows: 24,
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        shell_integration: false,
        ssh_integration: false,
        scrollback: 1000,
        name: None,
    };
    let open = || settled(script.client.open_terminal(ONCE, spec.clone(), WAIT));
    let (first, again) = (open()?, open()?);
    if first != again {
        return Err("the same call opened a second terminal".into());
    }
    Ok(first.id)
}

/// Asks what became of the call that opened terminal `id`.
pub(crate) fn heard_again(script: &Script, id: u64) -> Step {
    match script.client.ask(after("terminal/open", ONCE), WAIT)? {
        Reply::Terminal(opened) if opened.id == id => Ok(()),
        other => Err(Failed::Other(format!("not the terminal: {other:?}"))),
    }
}

pub(crate) fn run(script: &Script, id: u64) -> Step {
    let mut view = View::attach(script, id)?;
    view.sees("early")?;
    view.writer.write_all(b"one\n").map_err(|error| error.to_string())?;
    view.sees("got-one")?;
    let (columns, rows) = (100, 30);
    script.client.ask(Call::Resize { id, columns, rows }, WAIT)?;
    script.client.ask(Call::CloseTerminal { id }, WAIT)?;
    script.hears("terminal/ended")
}

struct View {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
    seen: Vec<u8>,
}

impl View {
    fn attach(script: &Script, id: u64) -> Step<View> {
        let io = |error: std::io::Error| Failed::Other(format!("the view: {error}"));
        let mut writer = script.endpoint.connect().map_err(io)?;
        let (columns, rows) = (80, 24);
        let call = Call::Attach {
            id,
            columns,
            rows,
            frames: None,
        };
        let frame = Message::Call { id: 7, call }
            .to_frame()
            .map_err(|error| io(error.into()))?;
        writer.write_all(&frame).map_err(io)?;
        let mut reader = BufReader::new(writer.try_clone().map_err(io)?);
        writer.set_read_timeout(Some(WAIT)).map_err(io)?;
        let body = ide_process::framing::read(&mut reader)
            .map_err(io)?
            .ok_or("the server hung up on the view")?;
        match Incoming::read(&body) {
            Incoming::Reply { id: 7, reply } => {
                reply.0.map_err(|why| {
                    if why.is(refusal::UNKNOWN) {
                        Failed::Unknown(why.reason)
                    } else {
                        Failed::Other(why.reason)
                    }
                })?;
            }
            other => return Err(Failed::Other(format!("an unexpected answer: {other:?}"))),
        }
        writer.set_read_timeout(Some(Duration::from_millis(50))).map_err(io)?;
        Ok(View {
            writer,
            reader,
            seen: Vec::new(),
        })
    }

    /// Waits until the terminal wrote `text`.
    fn sees(&mut self, text: &str) -> Step {
        until(&format!("`{text}` in the terminal"), || {
            let mut buffer = [0u8; 4096];
            if let Ok(read) = self.reader.read(&mut buffer) {
                self.seen.extend(buffer.iter().take(read));
            }
            let seen = String::from_utf8_lossy(&self.seen);
            Ok(seen.contains(text).then_some(()))
        })
    }
}
