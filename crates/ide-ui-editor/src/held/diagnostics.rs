//! The lines of an editor edited lately, which wait before they show a diagnostic at their end (E130).

use std::time::Instant;

/// The lines of an editor edited lately, with when.
#[derive(Default)]
pub(crate) struct Edits(pub(crate) Vec<(usize, Instant)>);
