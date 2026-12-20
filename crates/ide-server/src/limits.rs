//! What this build takes of the other side of a connection, and how a transport keeps to what that side said it takes.

use ide_rpc::{Call, Transport};
use ide_wire::{Capabilities, Limits, capability};

/// What either side of this build takes.
pub(crate) fn own() -> Limits {
    Limits {
        message_bytes: Some(ide_rpc::pieces::Limits::STANDARD.total as u64),
        piece_bytes: Some(ide_process::framing::MAX_MESSAGE as u64),
        ..Limits::default()
    }
}

/// What the server takes of a client that sends large messages in `pieces`, or else has one frame for each.
pub(crate) fn own_for(pieces: bool) -> Limits {
    let own = own();
    match pieces {
        true => own,
        false => Limits {
            message_bytes: own.piece_bytes,
            piece_bytes: None,
            ..own
        },
    }
}

/// Has `transport` send nothing above `limits` to the side that named them with what it `can`.
pub(crate) fn keep_to<C: Call>(transport: &Transport<C>, limits: &Limits, can: &Capabilities) {
    let bytes = |limit: Option<u64>| limit.map(|bytes| usize::try_from(bytes).unwrap_or(usize::MAX));
    if let Some(largest) = bytes(limits.message_bytes) {
        transport.limit(largest);
    }
    if can.can(capability::PIECES) {
        transport.send_in_pieces(bytes(limits.piece_bytes));
    }
}
