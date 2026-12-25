//! The headings of Markdown and the tables of TOML.

use ide_document::Text;
use tree_sitter::Node;

use super::{Found, Kind, child_of};
use crate::position::text_of;

/// The section `node` under its heading.
pub(super) fn markdown(text: &Text, node: Node<'_>) -> Option<Found> {
    if node.kind() != "section" {
        return None;
    }
    let heading = node.named_child(0)?;
    if !matches!(heading.kind(), "atx_heading" | "setext_heading") {
        return None;
    }
    let content = heading.child_by_field_name("heading_content")?;
    let name = text_of(text, content);
    Some((Kind::Section, name.trim().to_string(), content.byte_range()))
}

pub(super) fn toml(text: &Text, node: Node<'_>) -> Option<Found> {
    if !matches!(node.kind(), "table" | "table_array_element") {
        return None;
    }
    let name = ["dotted_key", "bare_key", "quoted_key"]
        .into_iter()
        .find_map(|kind| child_of(node, kind))?;
    Some((Kind::Module, text_of(text, name), name.byte_range()))
}
