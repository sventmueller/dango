use std::io::{self, BufReader, Read};

use ide_process::framing;
use ide_wire::{Call, Message};

/// The frames a network connection sends, with every call that manages the server's devices and listener replaced by
/// [`Call::NotOverNetwork`], so a paired device can neither pair others nor outlive its own revocation.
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
    let name = match call {
        Call::PairingCode => "pairing",
        Call::Devices => "the list of devices",
        Call::RevokeDevice { .. } => "revoking a device",
        Call::Network | Call::SetNetwork(_) => "the network settings",
        Call::PairDevice { .. } => "pairing",
        Call::HoldWorkspaces { .. } => "holding workspaces",
        _ => return body,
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
}
