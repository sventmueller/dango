//! The messages Dango's client and server send each other (docs/phase-22.md, E292), without the sockets they travel
//! over: JSON-RPC 2.0 in the `Content-Length` frames of `ide_base::framing`, with a handshake that agrees on one protocol
//! and names what each side can do ([`capability`]), limits and refusals ([`refusal`]). It needs no more of a system than
//! the standard library, so the server, the Mac, Linux and the iPhone share it (docs/phase-34.md, E511); `ide-wire` adds
//! the server's socket and hands all of this on. The README of `ide-wire` tells on one page how to speak it.
//!
//! ```
//! use ide_wire_types::{Call, Incoming, Message};
//!
//! let close = Call::CloseTerminal { id: 7 };
//! let body = Message::Call { id: 1, call: close.clone() }.to_body()?;
//! assert_eq!(body, br#"{"jsonrpc":"2.0","id":1,"method":"terminal/close","params":{"terminal":7}}"#);
//! assert_eq!(Incoming::read(&body), Incoming::Call { id: 1, call: Ok(close) });
//! # Ok::<(), serde_json::Error>(())
//! ```

#![deny(clippy::indexing_slicing)]

mod call;
pub mod capability;
mod content;
mod event;
mod exchange;
pub mod frames;
#[cfg(test)]
mod golden;
mod handshake;
mod message;
mod method;
mod network;
pub mod refusal;
mod reply;
pub mod session;
pub mod stored_reply;
mod tabs;
mod terminal;
mod variant;
mod workspaces;

pub use call::{Call, Earlier, Expected, Reach};
pub use capability::Capabilities;
pub use content::Content;
pub use event::Event;
pub use exchange::Exchange;
pub use frames::Frames;
pub use handshake::{
    Behind, ClientInfo, ClientKind, CloudInfo, Hello, Limits, OLDEST_PROTOCOL, OrdersInfo, PROTOCOL, Protocols, Status,
    Welcome, behind, negotiate, no_common_protocol,
};
pub use message::{Answered, FACTORY_SESSIONS, Incoming, Message, SERVER_SESSIONS};
pub use network::{
    Allowance, DeviceInfo, DeviceKind, DeviceList, EnrolledDevice, Listen, NetworkSettings, NetworkState, PairingCode,
    RevokedDevice, is_private, is_tailnet,
};
pub use refusal::Refusal;
pub use reply::{Reply, SessionEntry, SessionList};
pub use tabs::{KnownTab, NewTab, Opening, TabEntry, TabKind, TabList};
pub use terminal::{OpenedTerminal, TerminalFront, TerminalInfo, TerminalList, TerminalProgram, TerminalSpec};
pub use workspaces::{FolderList, NewWorkspace, WorkspaceEntry, WorkspaceList};
