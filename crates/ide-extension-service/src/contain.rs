//! What keeps a mistake in one call from ending the others.

use std::panic::{AssertUnwindSafe, catch_unwind};

use ide_extension_wire::Failure;

/// What `work` gives; a panic in it is a failure of this call alone.
pub(crate) fn contained<T>(work: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(Failure::Trapped("the service made a mistake".into())))
}
