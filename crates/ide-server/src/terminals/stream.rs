//! The connection of one view of a terminal, plain bytes or the frames of `ide_wire::frames` (E496).

use std::io::{self, Cursor, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use ide_server_common::seats::Seat;
use ide_terminal::Session;
use ide_wire::frames::{self, Frames, InFront};
use ide_wire::{Message, PROTOCOL, Reply, TerminalFront, refusal};

use super::heard::{Heard, heard};
use super::sizes::Cells;
use super::views::{Chunk, View};
use super::{Held, Terminals, size};

/// What an attach asks for: the terminal, the room its view has, and frames in place of plain bytes.
pub(crate) struct Asked {
    pub(crate) terminal: u64,
    pub(crate) size: Cells,
    pub(crate) frames: Option<Frames>,
}

/// Refuses call `call` and ends the connection.
pub(crate) fn refuse(call: i64, stream: &UnixStream, reply: Reply) -> io::Result<()> {
    let mut out = stream;
    out.write_all(&Message::Reply { id: call, reply }.to_frame()?)?;
    stream.shutdown(Shutdown::Both)
}

impl Terminals {
    /// Turns `stream` into a view of the terminal `asked` names, answering call `call` first; `early` is what the
    /// client sent right after its call. The view holds `seat` until its client goes.
    pub(crate) fn attach(
        &self,
        call: i64,
        asked: &Asked,
        (stream, seat): (UnixStream, Seat),
        early: Vec<u8>,
    ) -> io::Result<()> {
        let Some(held) = self.session(asked.terminal) else {
            let reason = format!("there is no terminal {}", asked.terminal);
            return refuse(call, &stream, Reply::refused_as(refusal::GONE, reason));
        };
        let mut out = stream.try_clone()?;
        let reply = Reply::Attached { protocol: PROTOCOL };
        out.write_all(&Message::Reply { id: call, reply }.to_frame()?)?;
        let framed = asked.frames.is_some();
        if framed {
            stream.set_read_timeout(Some(frames::SILENCE))?;
        }
        let id = self.next_view.fetch_add(1, Ordering::Relaxed);
        let view = View::new(&self.account, stream.try_clone()?, framed);
        held.join(id, &view, asked);
        self.account.relieve();
        std::thread::Builder::new()
            .name("terminal-view-out".into())
            .spawn(move || send_out(&view, out))?;
        std::thread::Builder::new()
            .name("terminal-view-in".into())
            .spawn(move || {
                if let Some(session) = held.session.get() {
                    if framed {
                        take_frames(&held, session, id, Cursor::new(early).chain(&stream));
                    } else {
                        take_bytes(&held, session, id, Cursor::new(early).chain(&stream));
                    }
                }
                held.leave(id);
                let _ = stream.shutdown(Shutdown::Both);
                drop(seat);
            })?;
        Ok(())
    }
}

impl Held {
    /// Adds `view`, beginning with what the terminal showed before, and has the program draw its screen again.
    fn join(&self, id: u64, view: &Arc<View>, asked: &Asked) {
        let mut sizes = self.sizes();
        if let Some(now) = sizes.join(id, view.is_framed(), asked.size) {
            self.relay().tell(frames::SIZE, &frames::of_size(now));
        }
        let now = sizes.now();
        let session = self.session.get();
        {
            let mut relay = self.relay();
            let modes = session.map(|session| session.input_modes().restoring());
            let first = match asked.frames {
                Some(Frames { history_bytes }) => {
                    let mut output = relay.recent(usize::try_from(history_bytes).unwrap_or(usize::MAX));
                    output.extend(modes.unwrap_or_default());
                    let mut first = frames::frames(frames::SIZE, &frames::of_size(now));
                    first.extend(frames::frames(frames::OUTPUT, &output));
                    if let Some((front, password)) = &*self.front() {
                        first.extend(frames::frames(frames::FRONT, &in_front(front, *password)));
                    }
                    first
                }
                None => {
                    let mut output = relay.recent(usize::MAX);
                    output.extend(modes.unwrap_or_default());
                    output
                }
            };
            view.offer(&Arc::from(first));
            relay.join(id, Arc::clone(view));
        }
        if let Some(session) = session {
            session.set_answers(!sizes.plain_leads());
            redraw(session, now);
        }
    }

    /// Takes view `id` out, whose client went away.
    fn leave(&self, id: u64) {
        let gone = self.relay().leave(id);
        if let Some(gone) = gone {
            gone.let_go();
        }
        self.change_size(|sizes| sizes.leave(id));
    }
}

/// The payload that says what runs in front.
pub(super) fn in_front(front: &TerminalFront, password: bool) -> Vec<u8> {
    let front = front.clone();
    serde_json::to_vec(&InFront { front, password }).unwrap_or_default()
}

/// Sets the size by way of one row less, so the program hears of a change and draws its screen again even where the
/// size stays the same.
fn redraw(session: &Session, (columns, rows): Cells) {
    if rows > 1 {
        session.resize(size(columns, rows - 1));
    }
    session.resize(size(columns, rows));
}

pub(super) fn send_out(view: &View, mut out: UnixStream) {
    while let Some(chunk) = view.next() {
        let chunk: Chunk = chunk;
        if out.write_all(&chunk).is_err() {
            break;
        }
    }
    view.let_go();
    let _ = out.shutdown(Shutdown::Both);
}

/// Types what a plain view sends. While a framed view sets the size, the server answers what the program asks, so the
/// plain one's emulator, whose screen has another size, does not.
fn take_bytes(held: &Held, session: &Session, view: u64, mut from: impl Read) {
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let read = match from.read(&mut buffer) {
            Ok(0) => return,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        };
        let Some(bytes) = buffer.get(..read) else { return };
        match heard(bytes) {
            Heard::Typed => held.change_size(|sizes| sizes.used(view)),
            Heard::Answered if !held.sizes().plain_leads() => continue,
            Heard::Answered | Heard::Noticed => {}
        }
        session.write(bytes.to_vec());
    }
}

/// Does what the frames of a framed view ask, until its client goes or stays silent.
fn take_frames(held: &Held, session: &Session, view: u64, mut from: impl Read) {
    while let Ok(Some((kind, payload))) = frames::read(&mut from) {
        match kind {
            frames::INPUT => {
                held.change_size(|sizes| sizes.used(view));
                session.write(payload);
            }
            frames::OWN_SIZE => {
                if let Some(room) = frames::size_of(&payload) {
                    held.change_size(|sizes| sizes.has_room(view, room));
                }
            }
            frames::TAKE_SIZE => held.change_size(|sizes| sizes.used(view)),
            // A sign of life, or a kind of a newer client.
            _ => {}
        }
    }
}
