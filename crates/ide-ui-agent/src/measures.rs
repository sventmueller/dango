//! The measures the composer and the requests pinned above it share.

use crate::style::chat;

/// The widest the composer gets at the default text size; it stands in the middle below a wider conversation.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub const INPUT_WIDTH: f64 = 852.0;
/// The room between the composer and the conversation's edges at the default text size.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub const INPUT_INSET: f64 = 14.0;

/// How wide the composer and the requests above it get in a conversation `column` wide, at the text size of now.
pub(crate) fn input_width(column: f64) -> f64 {
    (column - 2.0 * chat(INPUT_INSET)).min(chat(INPUT_WIDTH))
}
