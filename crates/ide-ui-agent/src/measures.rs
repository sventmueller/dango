//! The measures the composer and the requests pinned above it share.

/// The widest the composer gets; it stands in the middle below a wider conversation.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub const INPUT_WIDTH: f64 = 852.0;
/// The room between the composer and the conversation's edges.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub const INPUT_INSET: f64 = 14.0;
