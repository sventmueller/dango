//! What Dango's client and server say to each other (docs/phase-22.md, E292): JSON-RPC 2.0 in the `Content-Length`
//! frames of `ide_process::framing`, which `ide-rpc`'s transport carries, with a handshake that agrees on one protocol
//! and names what each side can do ([`capability`]), and the socket the server listens at, which only its user can reach
//! (E293). The messages are those of `ide-wire-types`, which every program builds; `README.md` tells on one page how to speak it.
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

mod endpoint;
pub mod handover;
mod network;
mod peer;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use endpoint::{Endpoint, Listening, MAX_SOCKET_PATH};
pub use ide_wire_types::*;
pub use network::{host_name, listen_addresses};
#[cfg(target_os = "macos")]
pub use peer::{is_signed, peer_is_signed};
pub use peer::{peer_pid, same_user};
