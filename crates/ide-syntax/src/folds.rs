//! Folds by syntax nodes: blocks and bodies between brackets, multi-line comments and strings, runs of comments and
//! of imports, and Python's indented bodies.

use ide_document::Text;
use ide_document::syntax::Fold;
use tree_sitter::{Node, Tree};

use crate::grammar::{Grammar, Rules};
use crate::structure::{last_line, line_at};

/// The folds of `tree`, a parse of `text` in `grammar`, ordered by first line with one per first line, the longest.
pub(crate) fn folds(grammar: Grammar, tree: &Tree, text: &Text) -> Vec<Fold> {
    let rules = grammar.rules();
    let mut out = Vec::new();
    let mut cursor = tree.walk();
    let mut descending = true;
    loop {
        if descending {
            let node = cursor.node();
            node_fold(rules, text, node, &mut out);
            runs(rules, text, node, &mut out);
            if cursor.goto_first_child() {
                continue;
            }
        }
        if cursor.goto_next_sibling() {
            descending = true;
        } else if cursor.goto_parent() {
            descending = false;
        } else {
            break;
        }
    }
    out.retain(|fold| fold.end > fold.start);
    out.sort_by_key(|fold| (fold.start, std::cmp::Reverse(fold.end)));
    out.dedup_by_key(|fold| fold.start);
    out
}

/// The fold of `node` itself, if its kind folds.
fn node_fold(rules: &Rules, text: &Text, node: Node<'_>, out: &mut Vec<Fold>) {
    let kind = node.kind();
    if !node.is_named() {
        return;
    }
    if rules.bracketed.contains(&kind) {
        if let Some(fold) = bracketed(text, node) {
            out.push(fold);
        }
    } else if rules.spans.contains(&kind) {
        out.push(Fold {
            start: line_at(text, node.start_byte()),
            end: last_line(text, node),
        });
    } else if rules.indented.contains(&kind) {
        let header = node.prev_sibling().map_or(node.start_byte(), |colon| colon.end_byte());
        out.push(Fold {
            start: line_at(text, header),
            end: last_line(text, node),
        });
    }
}

/// The fold of a node that ends in a closing bracket: from its first line to the line before the bracket when the
/// bracket begins its line, else to the bracket's line.
fn bracketed(text: &Text, node: Node<'_>) -> Option<Fold> {
    let close = node.child(node.child_count().checked_sub(1)?)?;
    if close.is_named() || !matches!(close.kind(), "}" | "]" | ")") {
        return None;
    }
    let start = line_at(text, node.start_byte());
    let close_line = line_at(text, close.start_byte());
    let rope = text.rope();
    let line_start = rope.try_line_to_byte(close_line).ok()?;
    let alone = rope
        .get_byte_slice(line_start..close.start_byte().max(line_start))
        .is_some_and(|before| before.bytes().all(|b| b == b' ' || b == b'\t'));
    let end = if alone { close_line.checked_sub(1)? } else { close_line };
    Some(Fold { start, end })
}

/// The folds of runs among the children of `parent`: comments on consecutive lines, and imports one after the other.
fn runs(rules: &Rules, text: &Text, parent: Node<'_>, out: &mut Vec<Fold>) {
    let mut comments: Option<Fold> = None;
    // A single import folds by its brackets, if it has any, so a run folds from two on.
    let mut imports: Option<(Fold, usize)> = None;
    let close = |run: Option<(Fold, usize)>, out: &mut Vec<Fold>| {
        out.extend(run.filter(|(_, count)| *count > 1).map(|(fold, _)| fold));
    };
    let mut cursor = parent.walk();
    for child in parent.named_children(&mut cursor) {
        let kind = child.kind();
        let (start, end) = (line_at(text, child.start_byte()), last_line(text, child));
        if rules.comments.contains(&kind) {
            comments = Some(match comments.take() {
                Some(run) if start <= run.end + 1 => Fold { start: run.start, end },
                Some(run) => {
                    out.push(run);
                    Fold { start, end }
                }
                None => Fold { start, end },
            });
            continue;
        }
        out.extend(comments.take());
        if rules.imports.contains(&kind) {
            imports = Some(match imports.take() {
                Some((run, count)) => (Fold { start: run.start, end }, count + 1),
                None => (Fold { start, end }, 1),
            });
        } else {
            close(imports.take(), out);
        }
    }
    out.extend(comments);
    close(imports, out);
}
