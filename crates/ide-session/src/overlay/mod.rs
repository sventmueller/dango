//! What the overlays of an agent show and ask, as data that crosses to the process that runs the session.

mod blocked;
mod calls;
pub mod model;

pub(crate) use calls::Carried;
pub use calls::{ActCall, Acted, Facts, ManageCall, ManageReply, PlaceSpec};
