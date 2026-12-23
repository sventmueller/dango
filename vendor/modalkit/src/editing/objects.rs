//! Dango: text objects that the application finds rather than `modalkit`, such as a function from a syntax tree or
//! lines by their indentation (E373).
//!
//! `editor_types::prelude::RangeType` cannot be extended from here, so such an object travels as
//! [RangeType::Bracketed] whose opening character is [HOST] and whose closing character names the object; its
//! `inclusive` flag says "around" rather than "inner". An [EditBuffer](super::buffer::EditBuffer) hands it to its
//! [HostObjects] when it resolves the range, so that counts, operators, Visual mode and `.` treat it like `a(`.

use crate::editing::cursor::Cursor;
use crate::editing::rope::EditRope;
use crate::prelude::{EditRange, RangeType};

/// The opening character of a [RangeType::Bracketed] that names an object of the application, from Unicode's private
/// use area so that no text holds it as a bracket.
pub const HOST: char = '\u{E000}';

/// The [RangeType] of the application's object `name`.
pub fn host_range(name: char) -> RangeType {
    RangeType::Bracketed(HOST, name)
}

/// The name of the application's object `range` stands for, if it stands for one.
pub fn host_object(range: &RangeType) -> Option<char> {
    match range {
        RangeType::Bracketed(HOST, name) => Some(*name),
        _ => None,
    }
}

/// Finds the application's objects in a buffer's text.
pub trait HostObjects: Send + Sync {
    /// The `count`-th object named `name` around `cursor` in `text`, the whole of it with `around` and its inside
    /// otherwise; `None` when there is none.
    fn range(
        &self,
        text: &EditRope,
        cursor: &Cursor,
        name: char,
        around: bool,
        count: usize,
    ) -> Option<EditRange<Cursor>>;
}
