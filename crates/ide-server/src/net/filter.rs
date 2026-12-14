use std::io::{self, BufReader, Read};

use ide_process::framing;
use ide_wire::{Call, Message, Reach};

/// The frames a network connection sends, with every call [`Call::reach`] keeps local, those that manage the server's
/// devices and listener, replaced by [`Call::NotOverNetwork`], so a paired device can neither pair others nor outlive
/// its own revocation.
pub(crate) struct Filter<R: Read> {
    input: BufReader<R>,
    pending: io::Cursor<Vec<u8>>,
}

impl<R: Read> Filter<R> {
    pub(crate) fn new(input: R) -> Filter<R> {
        Filter {
            input: BufReader::new(input),
            pending: io::Cursor::new(Vec::new()),
        }
    }
}

impl<R: Read> Read for Filter<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.pending.position() >= self.pending.get_ref().len() as u64 {
            let Some(body) = framing::read(&mut self.input)? else {
                return Ok(0);
            };
            self.pending = io::Cursor::new(framing::frame(&screen(body)));
        }
        self.pending.read(buffer)
    }
}

fn screen(body: Vec<u8>) -> Vec<u8> {
    let Ok(Message::Call { id, call }) = Message::from_body(&body) else {
        return body;
    };
    let Reach::Local(name) = call.reach() else {
        return body;
    };
    Message::Call {
        id,
        call: Call::NotOverNetwork { call: name.to_string() },
    }
    .to_body()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(calls: &[Call]) -> Vec<u8> {
        calls
            .iter()
            .enumerate()
            .flat_map(|(id, call)| {
                Message::Call {
                    id: i64::try_from(id).unwrap_or_default(),
                    call: call.clone(),
                }
                .to_frame()
            })
            .collect()
    }

    #[test]
    fn management_calls_are_replaced_and_others_pass() {
        let input = frames(&[Call::Status, Call::PairDevice { name: "x".into() }, Call::Terminals]);
        let mut filter = Filter::new(io::Cursor::new(input));
        let mut out = Vec::new();
        filter.read_to_end(&mut out).unwrap();
        let mut reader = BufReader::new(io::Cursor::new(out));
        let mut calls = Vec::new();
        while let Some(body) = framing::read(&mut reader).unwrap() {
            if let Ok(Message::Call { call, .. }) = Message::from_body(&body) {
                calls.push(call);
            }
        }
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0], Call::Status);
        assert!(matches!(calls[1], Call::NotOverNetwork { .. }));
        assert_eq!(calls[2], Call::Terminals);
    }

    #[test]
    fn the_filter_names_each_local_call_and_passes_the_others_unchanged() {
        let calls = [
            Call::Attach {
                id: 1,
                columns: 80,
                rows: 24,
            },
            Call::Shutdown,
            Call::Factory("{}".into()),
            Call::Devices,
            Call::RevokeDevice { id: "d".into() },
            Call::Network,
            Call::HoldWorkspaces {
                by: "mac".into(),
                workspaces: Vec::new(),
            },
        ];
        for call in calls {
            let body = Message::Call {
                id: 3,
                call: call.clone(),
            }
            .to_body();
            let expected = match call.reach() {
                Reach::Anywhere => call,
                Reach::Local(name) => Call::NotOverNetwork { call: name.into() },
            };
            assert_eq!(
                Message::from_body(&screen(body)).unwrap(),
                Message::Call { id: 3, call: expected }
            );
        }
    }
}
