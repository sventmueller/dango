//! Where a node of the tree lies in the document, and its text.

use ide_document::Text;
use tree_sitter::Node;

/// The document's line `byte` lies on.
pub(crate) fn line_at(text: &Text, byte: usize) -> usize {
    text.line_of(byte.min(text.rope().len_bytes()))
}

/// The line of the last character of `node`: a node that ends with its line break, as some comments do, ends on the
/// line the break closes.
pub(crate) fn last_line(text: &Text, node: Node<'_>) -> usize {
    let range = node.byte_range();
    let rope = text.rope();
    let mut end = range.end.min(rope.len_bytes());
    while end > range.start && matches!(rope.get_byte(end - 1), Some(b'\n' | b'\r')) {
        end -= 1;
    }
    line_at(text, end)
}

/// The UTF-16 offset of `byte`, or the end of the text past it.
pub(crate) fn utf16(text: &Text, byte: usize) -> usize {
    text.byte_to_utf16(byte).unwrap_or_else(|_| text.len_utf16())
}

pub(crate) fn text_of(text: &Text, node: Node<'_>) -> String {
    let range = node.byte_range();
    let rope = text.rope();
    let end = range.end.min(rope.len_bytes());
    let start = range.start.min(end);
    rope.get_byte_slice(start..end)
        .map(|slice| slice.to_string())
        .unwrap_or_default()
}
