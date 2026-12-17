//! What Dango's client and server say to each other (docs/phase-22.md, E292): calls with an id the other side answers
//! once, numbered events the server sends on its own, a handshake that agrees on one protocol version, and the
//! socket the server listens at, which only its user can reach (E293).
//!
//! Each message is JSON in the `Content-Length` frames of `ide_process::framing`, so `ide-rpc`'s transport carries it.
//!
//! ```
//! use ide_wire::{Call, ClientKind, Hello, Message};
//!
//! let hello = Message::Call { id: 1, call: Call::Hello(Hello::new(ClientKind::Cli, "1.0.0")) };
//! let body = hello.to_body();
//! assert_eq!(Message::from_body(&body).unwrap(), hello);
//! ```

#![deny(clippy::indexing_slicing)]

mod endpoint;
mod message;
mod network;
mod peer;
mod tabs;
mod workspaces;

pub use endpoint::{Endpoint, Listening, MAX_SOCKET_PATH};
pub use message::{
    Ask, Call, ClientInfo, ClientKind, CloudInfo, Event, Hello, Message, NoCommonProtocol, OLDEST_PROTOCOL, PROTOCOL,
    Reach, Reply, SERVER_SESSIONS, SESSIONS_PROTOCOL, SessionEntry, Status, TerminalFront, TerminalInfo,
    TerminalProgram, TerminalSpec, Welcome, negotiate, unreadable_call, unreadable_reply,
};
pub use network::{
    DeviceCredentials, DeviceInfo, Listen, NetworkSettings, NetworkState, PairingCode, is_tailnet, listen_addresses,
};
pub use peer::same_user;
pub use tabs::{KnownTab, NewTab, Opening, TABS_PROTOCOL, TabEntry, TabKind, TabList};
pub use workspaces::{FolderList, NewWorkspace, WORKSPACES_PROTOCOL, WorkspaceEntry, WorkspaceList};
