//! The symbols of PHP, Ruby, Lua and the shell.

use ide_document::Text;
use tree_sitter::Node;

use super::{Found, Kind, named, named_by};

pub(super) fn php(text: &Text, node: Node<'_>) -> Option<Found> {
    let kind = match node.kind() {
        "namespace_definition" => Kind::Module,
        "class_declaration" => Kind::Class,
        "interface_declaration" => Kind::Interface,
        "trait_declaration" => Kind::Trait,
        "enum_declaration" => Kind::Enum,
        "function_definition" => Kind::Function,
        "method_declaration" => Kind::Method,
        "const_element" => return named_by(text, node, "name", Kind::Const),
        _ => return None,
    };
    named(text, node, kind)
}

pub(super) fn ruby(text: &Text, node: Node<'_>, function: Kind) -> Option<Found> {
    match node.kind() {
        "module" => named(text, node, Kind::Module),
        "class" => named(text, node, Kind::Class),
        "method" => named(text, node, function),
        "singleton_method" => named(text, node, Kind::Method),
        "assignment" => {
            let name = node.child_by_field_name("left")?;
            (name.kind() == "constant").then(|| named_by(text, node, "constant", Kind::Const))?
        }
        _ => None,
    }
}

/// Lua's, where a function in a table, named `a.b` or `a:b`, counts as a method.
pub(super) fn lua(text: &Text, node: Node<'_>) -> Option<Found> {
    if node.kind() != "function_declaration" {
        return None;
    }
    let kind = match node.child_by_field_name("name")?.kind() {
        "identifier" => Kind::Function,
        _ => Kind::Method,
    };
    named(text, node, kind)
}

pub(super) fn shell(text: &Text, node: Node<'_>) -> Option<Found> {
    (node.kind() == "function_definition").then(|| named(text, node, Kind::Function))?
}
