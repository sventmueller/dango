//! The self-test's hooks of `lib.rs`, kept out of its production code; `probe` re-exports them.

/// What the self-test reads of the previews and asks of the decoding service.
pub(crate) mod selftest;
