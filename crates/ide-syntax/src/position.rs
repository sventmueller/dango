//! Where a node of the tree lies in the document, and its text.

use ide_document::Text;
use tree_sitter::{Node, Point};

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

/// The text of `node` in the pieces the document stores it in, as a query reads it.
pub(crate) fn bytes_of<'a>(text: &'a Text, node: Node<'_>) -> impl Iterator<Item = &'a [u8]> + use<'a> {
    let range = node.byte_range();
    let rope = text.rope();
    let end = range.end.min(rope.len_bytes());
    rope.byte_slice(range.start.min(end)..end).chunks().map(str::as_bytes)
}

/// Reads `text` for a parser, from a byte to the end of the piece it is stored in.
pub(crate) fn reader<'a>(text: &'a Text) -> impl FnMut(usize, Point) -> &'a [u8] {
    let rope = text.rope();
    move |byte, _| match rope.get_chunk_at_byte(byte) {
        Some((chunk, start, _, _)) if byte < rope.len_bytes() => &chunk.as_bytes()[byte - start..],
        _ => &[],
    }
}
