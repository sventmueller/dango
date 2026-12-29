//! Servers that know each other (docs/phase-44.md, E634–E638, E644, E645), without a network and without a window: the
//! messages of the add-on `servers` ([`wire`]), what one server allows another ([`rights`]), and the work one took on
//! for another ([`taken`]) or gave away ([`sent`]). The directory and the admission are in `ide-server-net`, the
//! conversation in `ide-server`.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

pub mod rights;
pub mod sent;
pub mod taken;
pub mod wire;
