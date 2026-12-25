//! The outline of a document: its functions, methods, types and constants, or its headings and tables, each with its
//! range and where its name is.

mod compiled;
mod marked;
mod scripted;

use std::ops::Range;

use ide_document::Text;
use tree_sitter::{Node, Tree};

use crate::grammar::Grammar;
use crate::position::{last_line, line_at, text_of, utf16};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A function outside a type.
    Function,
    /// A function of a type, a class, an implementation or a trait.
    Method,
    Class,
    Struct,
    Enum,
    Trait,
    Interface,
    Impl,
    /// A type alias or another named type.
    Type,
    /// A module or namespace.
    Module,
    /// A constant or a static.
    Const,
    /// A part of a text below a heading.
    Section,
}

impl Kind {
    /// Whether functions inside it are its methods.
    fn holds_methods(self) -> bool {
        matches!(
            self,
            Kind::Class | Kind::Struct | Kind::Enum | Kind::Trait | Kind::Interface | Kind::Impl
        )
    }
}

/// A symbol of the document, with ranges in UTF-16 code units and lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// Its name, as the code writes it; an implementation's is `impl Trait for Type`.
    pub name: String,
    pub kind: Kind,
    /// The whole symbol.
    pub range: Range<usize>,
    /// Its name.
    pub head: Range<usize>,
    /// The line of its name.
    pub head_line: usize,
    pub end_line: usize,
    /// How many symbols it is inside.
    pub depth: usize,
}

/// How deep nodes are looked into: a worker's stack holds as many frames of [`visit`], and no code nests as deep.
const DEEPEST: usize = 500;

/// The symbols of `tree`, a parse of `text` in `grammar`, each after the one it is inside.
pub(crate) fn outline(grammar: Grammar, tree: &Tree, text: &Text) -> Vec<Symbol> {
    let mut out = Vec::new();
    if has_symbols(grammar) {
        visit(grammar, text, tree.root_node(), &mut Vec::new(), &mut out, DEEPEST);
    }
    out
}

/// Whether [`classify`] finds symbols in `grammar` at all.
fn has_symbols(grammar: Grammar) -> bool {
    !matches!(
        grammar,
        Grammar::Json | Grammar::Css | Grammar::Scss | Grammar::Html | Grammar::MarkdownInline | Grammar::Yaml
    )
}

/// Adds the symbols of `node` and `levels` below it to `out`; `around` holds the kinds of the symbols it is inside.
fn visit(grammar: Grammar, text: &Text, node: Node<'_>, around: &mut Vec<Kind>, out: &mut Vec<Symbol>, levels: usize) {
    let found = classify(grammar, text, node, around.last().copied());
    for (kind, name, head) in &found {
        out.push(Symbol {
            name: name.clone(),
            kind: *kind,
            range: utf16(text, node.start_byte())..utf16(text, node.end_byte()),
            head: utf16(text, head.start)..utf16(text, head.end),
            head_line: line_at(text, head.start),
            end_line: last_line(text, node),
            depth: around.len(),
        });
    }
    let entered = found.first().map(|(kind, _, _)| *kind);
    if let Some(kind) = entered {
        around.push(kind);
    }
    if let Some(levels) = levels.checked_sub(1) {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            visit(grammar, text, child, around, out, levels);
        }
    }
    if entered.is_some() {
        around.pop();
    }
}

/// A symbol `node` declares: its kind, its name and the bytes of its name.
type Found = (Kind, String, Range<usize>);

/// The symbols `node` declares, inside a symbol of kind `parent`.
fn classify(grammar: Grammar, text: &Text, node: Node<'_>, parent: Option<Kind>) -> Vec<Found> {
    let in_type = parent.is_some_and(Kind::holds_methods);
    let function = if in_type { Kind::Method } else { Kind::Function };
    match grammar {
        Grammar::Rust => rust(text, node, function).into_iter().collect(),
        Grammar::Go => go(text, node),
        Grammar::TypeScript | Grammar::Tsx | Grammar::JavaScript => script(text, node, function, parent.is_none()),
        Grammar::Python => python(text, node, function, parent.is_none()).into_iter().collect(),
        Grammar::C | Grammar::Cpp => compiled::c(text, node, function).into_iter().collect(),
        Grammar::ObjectiveC => compiled::objective_c(text, node).into_iter().collect(),
        Grammar::CSharp => compiled::csharp(text, node).into_iter().collect(),
        Grammar::Swift => compiled::swift(text, node, function, parent.is_none())
            .into_iter()
            .collect(),
        Grammar::Java => compiled::java(text, node).into_iter().collect(),
        Grammar::Php => scripted::php(text, node).into_iter().collect(),
        Grammar::Ruby => scripted::ruby(text, node, function).into_iter().collect(),
        Grammar::Lua => scripted::lua(text, node).into_iter().collect(),
        Grammar::Shell => scripted::shell(text, node).into_iter().collect(),
        Grammar::Markdown => marked::markdown(text, node).into_iter().collect(),
        Grammar::Toml => marked::toml(text, node).into_iter().collect(),
        Grammar::Json | Grammar::Css | Grammar::Scss | Grammar::Html | Grammar::MarkdownInline | Grammar::Yaml => {
            Vec::new()
        }
    }
}

/// `node`'s field `name` as a symbol of kind `kind`.
fn named(text: &Text, node: Node<'_>, kind: Kind) -> Option<Found> {
    let name = node.child_by_field_name("name")?;
    Some((kind, text_of(text, name), name.byte_range()))
}

/// The first child of `node` that is of `kind`, as a symbol of kind `symbol`.
fn named_by(text: &Text, node: Node<'_>, kind: &str, symbol: Kind) -> Option<Found> {
    let name = child_of(node, kind)?;
    Some((symbol, text_of(text, name), name.byte_range()))
}

/// The first child of `node` that is of `kind`.
fn child_of<'tree>(node: Node<'tree>, kind: &str) -> Option<Node<'tree>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).find(|child| child.kind() == kind)
}

fn rust(text: &Text, node: Node<'_>, function: Kind) -> Option<Found> {
    let kind = match node.kind() {
        "function_item" => function,
        "function_signature_item" => Kind::Method,
        "struct_item" | "union_item" => Kind::Struct,
        "enum_item" => Kind::Enum,
        "trait_item" => Kind::Trait,
        "type_item" => Kind::Type,
        "const_item" | "static_item" => Kind::Const,
        "mod_item" => Kind::Module,
        "impl_item" => {
            let ty = node.child_by_field_name("type")?;
            let name = match node.child_by_field_name("trait") {
                Some(tr) => format!("impl {} for {}", text_of(text, tr), text_of(text, ty)),
                None => format!("impl {}", text_of(text, ty)),
            };
            return Some((Kind::Impl, name, ty.byte_range()));
        }
        _ => return None,
    };
    named(text, node, kind)
}

fn go(text: &Text, node: Node<'_>) -> Vec<Found> {
    let found = match node.kind() {
        "function_declaration" => named(text, node, Kind::Function),
        "method_declaration" => named(text, node, Kind::Method),
        "type_spec" | "type_alias" => {
            let kind = match node.child_by_field_name("type").map(|ty| ty.kind()) {
                Some("struct_type") => Kind::Struct,
                Some("interface_type") => Kind::Interface,
                _ => Kind::Type,
            };
            named(text, node, kind)
        }
        "const_spec" => named(text, node, Kind::Const),
        _ => None,
    };
    found.into_iter().collect()
}

/// TypeScript's, TSX's and JavaScript's; `top` when no symbol is around `node`.
fn script(text: &Text, node: Node<'_>, function: Kind, top: bool) -> Vec<Found> {
    let found = match node.kind() {
        "function_declaration" | "generator_function_declaration" => named(text, node, Kind::Function),
        "class_declaration" | "abstract_class_declaration" | "class" => named(text, node, Kind::Class),
        "method_definition" | "method_signature" | "abstract_method_signature" => named(text, node, Kind::Method),
        "interface_declaration" => named(text, node, Kind::Interface),
        "type_alias_declaration" => named(text, node, Kind::Type),
        "enum_declaration" => named(text, node, Kind::Enum),
        "internal_module" | "module" => named(text, node, Kind::Module),
        "lexical_declaration" if top && is_const(node) => return constants(text, node, function),
        _ => None,
    };
    found.into_iter().collect()
}

/// Whether a lexical declaration declares constants.
fn is_const(node: Node<'_>) -> bool {
    node.child(0).is_some_and(|keyword| keyword.kind() == "const")
}

/// The constants of a `const` declaration, those whose value is a function as functions.
fn constants(text: &Text, node: Node<'_>, function: Kind) -> Vec<Found> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|declarator| declarator.kind() == "variable_declarator")
        .filter_map(|declarator| {
            let name = declarator.child_by_field_name("name")?;
            if name.kind() != "identifier" {
                return None;
            }
            let value = declarator.child_by_field_name("value").map(|value| value.kind());
            let kind = match value {
                Some("arrow_function" | "function_expression" | "function") => function,
                _ => Kind::Const,
            };
            Some((kind, text_of(text, name), name.byte_range()))
        })
        .collect()
}

/// Python's; `top` when no symbol is around `node`.
fn python(text: &Text, node: Node<'_>, function: Kind, top: bool) -> Option<Found> {
    match node.kind() {
        "function_definition" => named(text, node, function),
        "class_definition" => named(text, node, Kind::Class),
        "assignment" if top && node.parent()?.parent()?.kind() == "module" => {
            let left = node.child_by_field_name("left")?;
            let name = text_of(text, left);
            let constant = left.kind() == "identifier"
                && name.chars().any(|c| c.is_ascii_uppercase())
                && name
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
            constant.then(|| (Kind::Const, name, left.byte_range()))
        }
        _ => None,
    }
}
