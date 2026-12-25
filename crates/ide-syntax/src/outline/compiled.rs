//! The symbols of C and its relatives, C#, Java and Swift.

use ide_document::Text;
use tree_sitter::Node;

use super::{Found, Kind, child_of, named, named_by};
use crate::position::text_of;

/// How many declarators a function's name may be wrapped in, such as the pointers of its result.
const DECLARATORS: usize = 16;

/// C's and C++'s; a type counts where its body is, not where it is only named.
pub(super) fn c(text: &Text, node: Node<'_>, function: Kind) -> Option<Found> {
    let kind = match node.kind() {
        "function_definition" => return defined_function(text, node, function),
        "struct_specifier" | "union_specifier" => Kind::Struct,
        "class_specifier" => Kind::Class,
        "enum_specifier" => Kind::Enum,
        "namespace_definition" => return named(text, node, Kind::Module),
        "alias_declaration" => return named(text, node, Kind::Type),
        "type_definition" => {
            let name = node.child_by_field_name("declarator")?;
            return (name.kind() == "type_identifier").then(|| (Kind::Type, text_of(text, name), name.byte_range()));
        }
        _ => return None,
    };
    node.child_by_field_name("body")?;
    named(text, node, kind)
}

/// The function `node` defines, whose name is inside its declarators; one named with its class, as `A::b`, is a method.
fn defined_function(text: &Text, node: Node<'_>, function: Kind) -> Option<Found> {
    let mut name = node;
    for _ in 0..DECLARATORS {
        let Some(inner) = name
            .child_by_field_name("declarator")
            .or_else(|| child_of(name, "function_declarator"))
        else {
            break;
        };
        name = inner;
    }
    let kind = match name.kind() {
        "qualified_identifier" => Kind::Method,
        "identifier" | "field_identifier" | "destructor_name" | "operator_name" | "operator_cast" => function,
        _ => return None,
    };
    Some((kind, text_of(text, name), name.byte_range()))
}

pub(super) fn objective_c(text: &Text, node: Node<'_>) -> Option<Found> {
    match node.kind() {
        "class_interface" => named_by(text, node, "identifier", Kind::Class),
        "class_implementation" => named_by(text, node, "identifier", Kind::Impl),
        "protocol_declaration" => named_by(text, node, "identifier", Kind::Interface),
        "method_declaration" | "method_definition" => selector(text, node),
        _ => c(text, node, Kind::Function),
    }
}

/// The method `node` declares under its selector, such as `tableView:didSelect:`.
fn selector(text: &Text, node: Node<'_>) -> Option<Found> {
    let first = child_of(node, "identifier")?;
    let mut name = String::new();
    let mut cursor = node.walk();
    for part in node.named_children(&mut cursor) {
        match part.kind() {
            "identifier" => name.push_str(&text_of(text, part)),
            "method_parameter" => name.push(':'),
            _ => {}
        }
    }
    Some((Kind::Method, name, first.byte_range()))
}

pub(super) fn csharp(text: &Text, node: Node<'_>) -> Option<Found> {
    let kind = match node.kind() {
        "namespace_declaration" | "file_scoped_namespace_declaration" => Kind::Module,
        "class_declaration" | "record_declaration" => Kind::Class,
        "struct_declaration" => Kind::Struct,
        "interface_declaration" => Kind::Interface,
        "enum_declaration" => Kind::Enum,
        "delegate_declaration" => Kind::Type,
        "method_declaration" | "constructor_declaration" | "destructor_declaration" => Kind::Method,
        "local_function_statement" => Kind::Function,
        _ => return None,
    };
    named(text, node, kind)
}

pub(super) fn java(text: &Text, node: Node<'_>) -> Option<Found> {
    let kind = match node.kind() {
        "class_declaration" | "record_declaration" => Kind::Class,
        "interface_declaration" | "annotation_type_declaration" => Kind::Interface,
        "enum_declaration" => Kind::Enum,
        "method_declaration" | "constructor_declaration" | "compact_constructor_declaration" => Kind::Method,
        _ => return None,
    };
    named(text, node, kind)
}

/// Swift's; `top` when no symbol is around `node`. Its grammar calls structs, enums, actors and extensions classes too
/// and tells them apart by their keyword.
pub(super) fn swift(text: &Text, node: Node<'_>, function: Kind, top: bool) -> Option<Found> {
    match node.kind() {
        "class_declaration" => {
            let mut cursor = node.walk();
            let kind = node.children(&mut cursor).find_map(|child| match child.kind() {
                "class" | "actor" => Some(Kind::Class),
                "struct" => Some(Kind::Struct),
                "enum" => Some(Kind::Enum),
                "extension" => Some(Kind::Impl),
                _ => None,
            })?;
            let (kind, name, head) = named(text, node, kind)?;
            let name = if kind == Kind::Impl {
                format!("extension {name}")
            } else {
                name
            };
            Some((kind, name, head))
        }
        "protocol_declaration" => named(text, node, Kind::Interface),
        "typealias_declaration" => named(text, node, Kind::Type),
        "function_declaration" => named(text, node, function),
        "protocol_function_declaration" => named(text, node, Kind::Method),
        "init_declaration" => named_by(text, node, "init", Kind::Method),
        "deinit_declaration" => named_by(text, node, "deinit", Kind::Method),
        "property_declaration" if top && is_let(text, node) => {
            let pattern = node.child_by_field_name("name")?;
            let name = pattern.child_by_field_name("bound_identifier")?;
            Some((Kind::Const, text_of(text, name), name.byte_range()))
        }
        _ => None,
    }
}

fn is_let(text: &Text, node: Node<'_>) -> bool {
    child_of(node, "value_binding_pattern").is_some_and(|keyword| text_of(text, keyword) == "let")
}
