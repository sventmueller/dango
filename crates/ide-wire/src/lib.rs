//! What Dango's client and server say to each other (docs/phase-22.md, E292): JSON-RPC 2.0 in the `Content-Length`
//! frames of `ide_process::framing`, which `ide-rpc`'s transport carries, with a handshake that agrees on one protocol
//! and names what each side can do ([`capability`]), and the socket the server listens at, which only its user can reach
//! (E293). `README.md` tells on one page how to speak it.
//!
//! ```
//! use ide_wire::{Call, Incoming, Message};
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
mod endpoint;
mod event;
pub mod frames;
#[cfg(test)]
mod golden;
pub mod handover;
mod handshake;
mod message;
mod method;
mod network;
mod peer;
pub mod refusal;
mod reply;
pub mod session;
pub mod stored_reply;
mod tabs;
mod terminal;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod variant;
mod workspaces;

pub use call::{Call, Earlier, Expected, Reach};
pub use capability::Capabilities;
pub use content::Content;
pub use endpoint::{Endpoint, Listening, MAX_SOCKET_PATH};
pub use event::Event;
pub use frames::Frames;
pub use handshake::{
    Behind, ClientInfo, ClientKind, CloudInfo, Hello, Limits, OLDEST_PROTOCOL, OrdersInfo, PROTOCOL, Protocols, Status,
    Welcome, behind, negotiate,
};
pub use message::{Answered, FACTORY_SESSIONS, Incoming, Message, SERVER_SESSIONS};
pub use network::{
    Allowance, DeviceInfo, DeviceKind, DeviceList, EnrolledDevice, Listen, NetworkSettings, NetworkState, PairingCode,
    RevokedDevice, host_name, is_private, is_tailnet, listen_addresses,
};
pub use peer::same_user;
pub use refusal::Refusal;
pub use reply::{Reply, SessionEntry, SessionList};
pub use tabs::{KnownTab, NewTab, Opening, TabEntry, TabKind, TabList};
pub use terminal::{OpenedTerminal, TerminalFront, TerminalInfo, TerminalList, TerminalProgram, TerminalSpec};
pub use workspaces::{FolderList, NewWorkspace, WorkspaceEntry, WorkspaceList};
