//! How the Mac hands the iPhones the servers it is connected to (docs/phase-32.md, E466), without a window: the iPhones
//! this Mac knows with the user's yes or no (`phones`), what they lack at a server (`plan`), the records in iCloud
//! that hand it on (`records`), and one look that carries both out (`look`). The app shows the question about a new iPhone, reaches
//! iCloud and keeps what a look came to.

#![forbid(unsafe_code)]

mod look;
mod phones;
mod plan;
mod records;
pub mod remote;
mod removed;

pub use look::{LOOK_UP, Make, Outcome, Saved, Way, hand_on, held, settled};
pub use phones::{Asked, PHONES, Phones};
pub use records::{Found, Own};
pub use removed::{REMOVED, change_removed};
