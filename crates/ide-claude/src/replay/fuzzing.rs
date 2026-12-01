//! Entry points for the fuzz targets in `fuzz/`.

use std::time::{Duration, SystemTime};

use ide_process::framing::{self, Line};
use ide_thread::fuzzing::Replay as Checked;
use ide_thread::{Thread, ThreadId};
use serde_json::Value;

use super::{Replay, SENT};
use crate::capabilities::Capabilities;
use crate::control::Incoming;
use crate::protocol::{self, Message, System};

/// Reads `bytes` as the session reads the CLI's output, from a pipe whose pieces the first byte sizes: line by line
/// with the session's limit, each frame through what the session learns from it and through the mapping, into a
/// thread that checks every change it reports. Lines starting with `>> ` are what the app sent, as in a recording, so
/// that its requests and answers take part; the first byte's top bit plays a resumed session.
pub fn stream_json(bytes: &[u8]) {
    let Some((&pick, rest)) = bytes.split_first() else {
        return;
    };
    let mut reader = ide_process::fuzzing::trickle(rest, usize::from(pick % 64) + 1, 4096);
    let thread = || Thread::new(ThreadId::new(), crate::AGENT, "/");
    let mut replay = Replay::new(thread(), SystemTime::UNIX_EPOCH, Duration::from_millis(250));
    if pick >= 128 {
        replay = replay.resumed();
    }
    let mut checked = Checked::new(thread());
    let mut caps = Capabilities::default();
    let mut line = Vec::new();
    while let Ok(Line::Read | Line::TooLong) = framing::read_line(&mut reader, &mut line, crate::session::LINE_LIMIT) {
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end();
        let now = replay.clock;
        replay.clock += replay.step;
        let updates = match text.strip_prefix(SENT) {
            Some(frame) => serde_json::from_str::<Value>(frame).map_or_else(|_| Vec::new(), |v| replay.sent(&v, now)),
            None => match protocol::parse(text) {
                Ok(message) => {
                    learn(&message, &mut caps);
                    replay.received(message, now)
                }
                Err(_) => Vec::new(),
            },
        };
        updates.into_iter().for_each(|update| checked.apply(update));
    }
    let end = replay.clock;
    replay
        .mapper
        .ended(end)
        .into_iter()
        .for_each(|update| checked.apply(update));
}

/// What the session takes from `message` besides the thread's updates.
fn learn(message: &Message, caps: &mut Capabilities) {
    match message {
        Message::System(System::Init(init)) => caps.learn_init(init),
        Message::Assistant(assistant) => {
            let _ = crate::mapping::sign_in_problem(assistant);
        }
        Message::Result(result) => {
            let _ = crate::mapping::rewind_rejected(result);
        }
        Message::ControlRequest { request, .. } => {
            if let Incoming::HookCallback { callback_id, input } = Incoming::read(request) {
                let _ = crate::hooks::hook_answer(&callback_id, &input);
            }
        }
        _ => {}
    }
}
