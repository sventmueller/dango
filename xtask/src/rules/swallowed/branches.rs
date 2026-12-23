//! The branches on a `Result`: whether a pattern takes only its `Ok`, and whether the branch for the error tells anybody.

use proc_macro2::LineColumn;
use syn::visit::{self, Visit};
use syn::{BinOp, Expr, ExprLet, ExprMatch, Pat, UnOp};

use super::TESTS;
use crate::source::{line, name};

/// What a branch calls, names or makes to tell of a failure, as a whole name.
const TELLING: [&str; 5] = ["Err", "report", "t", "tf", "bail"];

/// What the name of something that tells of a failure contains, whatever its case.
const FAILING: [&str; 8] = [
    "fail", "error", "unread", "warn", "broken", "invalid", "damaged", "unknown",
];

/// The macros that tell.
const SAYING: [&str; 5] = ["eprintln", "println", "panic", "unreachable", "bail"];

/// Whether `pat` takes the value of an `Ok`.
pub(super) fn takes_ok(pat: &Pat) -> bool {
    match pat {
        Pat::TupleStruct(taken) => taken.path.segments.last().is_some_and(|last| last.ident == "Ok"),
        Pat::Paren(inner) => takes_ok(&inner.pat),
        Pat::Or(any) => any.cases.iter().all(takes_ok),
        _ => false,
    }
}

/// Whether `pat` takes an `Err` without its error, or anything at all.
fn takes_unseen_error(pat: &Pat) -> bool {
    match pat {
        Pat::Wild(_) => true,
        Pat::TupleStruct(taken) => {
            taken.path.segments.last().is_some_and(|last| last.ident == "Err")
                && taken.elems.iter().all(|error| match error {
                    Pat::Wild(_) | Pat::Rest(_) => true,
                    Pat::Ident(bound) => name(&bound.ident).starts_with('_'),
                    _ => false,
                })
        }
        Pat::Paren(inner) => takes_unseen_error(&inner.pat),
        Pat::Guard(guarded) => takes_unseen_error(&guarded.pat),
        Pat::Or(any) => any.cases.iter().any(takes_unseen_error),
        _ => false,
    }
}

/// Whether `pat` takes an `Err` and looks at its error.
fn takes_seen_error(pat: &Pat) -> bool {
    match pat {
        Pat::TupleStruct(taken) => {
            taken.path.segments.last().is_some_and(|last| last.ident == "Err") && !takes_unseen_error(pat)
        }
        Pat::Paren(inner) => takes_seen_error(&inner.pat),
        Pat::Guard(guarded) => takes_seen_error(&guarded.pat),
        Pat::Or(any) => any.cases.iter().any(takes_seen_error),
        _ => false,
    }
}

/// The line of the arm of `choice`, a match on a `Result`, that takes its error unseen and tells nobody, unless another
/// arm sorts the errors out before.
pub(super) fn silent_arm(choice: &ExprMatch) -> Option<usize> {
    if choice.arms.iter().any(|arm| takes_seen_error(&arm.pat)) {
        return None;
    }
    let arm = choice.arms.iter().find(|arm| takes_unseen_error(&arm.pat))?;
    (!tells(&arm.body)).then(|| line(syn::spanned::Spanned::span(&arm.pat)))
}

/// The `let`s of the condition `cond`, also between `&&`.
pub(super) fn lets(cond: &Expr) -> Vec<&ExprLet> {
    match cond {
        Expr::Let(tried) => vec![tried],
        Expr::Binary(both) if matches!(both.op, BinOp::And(_)) => {
            let mut found = lets(&both.left);
            found.extend(lets(&both.right));
            found
        }
        _ => Vec::new(),
    }
}

/// Where the condition `cond` asks whether a call went well, by the place of each method's name.
pub(super) fn tests(cond: &Expr) -> Vec<LineColumn> {
    match cond {
        Expr::MethodCall(call) if TESTS.iter().any(|test| call.method == test) => vec![call.method.span().start()],
        Expr::Paren(inner) => tests(&inner.expr),
        Expr::Unary(not) if matches!(not.op, UnOp::Not(_)) => tests(&not.expr),
        Expr::Binary(both) if matches!(both.op, BinOp::And(_) | BinOp::Or(_)) => {
            let mut found = tests(&both.left);
            found.extend(tests(&both.right));
            found
        }
        _ => Vec::new(),
    }
}

/// Whether the branch `other` tells of the failure: it reports or shows something, or answers with an error itself.
pub(super) fn tells(other: &Expr) -> bool {
    let mut telling = Telling(false);
    telling.visit_expr(other);
    telling.0
}

pub(super) fn block_tells(block: &syn::Block) -> bool {
    let mut telling = Telling(false);
    telling.visit_block(block);
    telling.0
}

struct Telling(bool);

impl Telling {
    fn named(&mut self, ident: &syn::Ident) {
        let name = name(ident);
        let lower = name.to_lowercase();
        self.0 |= TELLING.contains(&name.as_str()) || FAILING.iter().any(|part| lower.contains(part));
    }
}

impl<'ast> Visit<'ast> for Telling {
    fn visit_path(&mut self, path: &'ast syn::Path) {
        for segment in &path.segments {
            self.named(&segment.ident);
        }
        visit::visit_path(self, path);
    }

    /// A pattern names an error without telling of it.
    fn visit_pat(&mut self, _: &'ast Pat) {}

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.named(&call.method);
        visit::visit_expr_method_call(self, call);
    }

    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        if let syn::Member::Named(ident) = &field.member {
            self.named(ident);
        }
        visit::visit_field_value(self, field);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.0 |= mac
            .path
            .segments
            .last()
            .is_some_and(|last| SAYING.iter().any(|saying| last.ident == saying));
    }
}
