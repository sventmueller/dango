//! The transport language servers and debug adapters share: `Content-Length` frames over a pair of byte streams,
//! calls that wait for an answer until a deadline, and requests from the other side that are always answered.
//!
//! Two threads per transport: one reads and hands each frame's body to a [`Receiver`], one writes from a queue bounded
//! by count and by payload bytes so a caller never waits on a full pipe, with room kept for cancelling and answering;
//! a write that fails closes the transport. A caller may place an urgent message before those that wait ([`Place`]);
//! without that, messages are written in the order they were sent. Between two sides that both can, a large message
//! leaves in pieces that urgent ones pass between ([`pieces`]). Calls whose deadline passed expire on the app's one
//! timer thread (`ide_core::timer`); a deadline measures silence, so a call waits on while its frame is written or a
//! frame arrives that may be its answer, as long as it moves faster than a drip (`flow.rs`). What a body means —
//! JSON-RPC for `ide-lsp`, the Debug Adapter Protocol for `ide-dap` — is the receiver's business.
//!
//! ```
//! use std::io::Write;
//! use std::sync::{Arc, mpsc};
//! use std::time::Duration;
//!
//! use ide_rpc::{Call, Receiver, RequestId, Transport};
//!
//! struct Answer(mpsc::Sender<Option<Vec<u8>>>);
//!
//! impl Call for Answer {
//!     fn closed(self) {
//!         let _ = self.0.send(None);
//!     }
//!     fn expired(self, _: RequestId, _: &Transport<Self>) {
//!         let _ = self.0.send(None);
//!     }
//! }
//!
//! struct Echo;
//!
//! impl Receiver<Answer> for Echo {
//!     fn receive(&self, transport: &Arc<Transport<Answer>>, body: &[u8]) {
//!         let id = RequestId::new(i64::from(body[0]));
//!         if let Some(answer) = transport.take(id) {
//!             let _ = answer.0.send(Some(body.to_vec()));
//!         }
//!     }
//!     fn ended(&self) {}
//! }
//!
//! let (input, mut peer_out) = std::io::pipe()?;
//! let (_peer_in, output) = std::io::pipe()?;
//! let transport = Transport::start(input, output, Arc::new(Echo), "rpc", "doc")?;
//! let (tx, rx) = mpsc::channel();
//! let id = transport.next_id();
//! transport.call(id, ide_process::framing::frame(b"ask"), Duration::from_secs(5), Answer(tx)).unwrap();
//! peer_out.write_all(&ide_process::framing::frame(&[u8::try_from(id.get()).unwrap(), b'!']))?;
//! assert_eq!(rx.recv().unwrap(), Some(vec![1, b'!']));
//! # Ok::<(), std::io::Error>(())
//! ```

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

mod flow;
mod message;
pub mod pieces;
mod queue;
mod responder;
mod transport;

pub use message::{RequestId, SendError};
pub use queue::{Held, Place};
pub use responder::Responder;
pub use transport::{Call, Receiver, Transport, contained};
