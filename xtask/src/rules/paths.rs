//! Production code tells the paths of the agents' sessions apart without a catch-all, so the compiler names every
//! place a new path leaves open (E512). A `match` over them lists each; a check of single paths (`matches!`, `==`,
//! `if let`) says of a new one that it is none of them without anybody deciding so, and asks `PathKind::traits`
//! instead.

use syn::parse::{Parse, ParseStream, Parser};
use syn::{BinOp, Expr, Pat};

use crate::source::{Build, Cx, Hooks, line};

/// The enum with one variant per path, which every crate sees.
const KIND: &str = "PathKind";

/// The crate that runs the sessions, whose own enums have a variant per path as well.
const SESSIONS: &str = "crates/ide-session/src/";

/// The sessions behind a handle by path, which [`SESSIONS`] may tell apart only as it does [`KIND`].
const INNER: &str = "Inner";

/// The enums of [`SESSIONS`] with what each path needs to start, whose single variants it may open for that.
const STARTS: [&str; 3] = ["AgentPath", "PortablePath", "Way"];

/// The places that tell paths apart so that a new one passes unseen.
#[derive(Default)]
pub(super) struct Paths {
    pub(super) problems: Vec<String>,
}

impl Paths {
    fn report(&mut self, cx: &Cx, span: proc_macro2::Span, what: &str) {
        self.problems.push(format!(
            "{}:{}: {what}, so a new path passes unseen; list every path or ask PathKind::traits (E512)",
            cx.source.relative,
            line(span),
        ));
    }
}

impl Hooks for Paths {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        if cx.build() != Build::Production {
            return;
        }
        match expr {
            Expr::Match(matched) => {
                let over_paths = matched.arms.iter().any(|arm| names(cx, &arm.pat, Of::Match));
                let rest = (matched.arms.iter()).find(|arm| takes_all(&arm.pat));
                if let Some(rest) = rest.filter(|_| over_paths) {
                    let span = syn::spanned::Spanned::span(&rest.pat);
                    self.report(cx, span, "a match over the agents' paths with a catch-all arm");
                }
            }
            Expr::Binary(binary) if matches!(binary.op, BinOp::Eq(_) | BinOp::Ne(_)) => {
                if [&binary.left, &binary.right].into_iter().any(|side| is_kind(cx, side)) {
                    let span = syn::spanned::Spanned::span(&binary.op);
                    self.report(cx, span, "a comparison with one agent's path");
                }
            }
            Expr::Let(tested) if names(cx, &tested.pat, Of::Check) => {
                self.report(cx, tested.let_token.span, "a test for single agents' paths");
            }
            _ => {}
        }
    }

    fn local(&mut self, cx: &Cx, local: &syn::Local) {
        let refutable = local.init.as_ref().is_some_and(|init| init.diverge.is_some());
        if cx.build() == Build::Production && refutable && names(cx, &local.pat, Of::Check) {
            self.report(cx, local.let_token.span, "a test for single agents' paths");
        }
    }

    fn mac(&mut self, cx: &Cx, mac: &syn::Macro) {
        if cx.build() != Build::Production || !mac.path.is_ident("matches") {
            return;
        }
        let Ok(Tested(pat)) = Tested::parse.parse2(mac.tokens.clone()) else {
            return;
        };
        if names(cx, &pat, Of::Check) {
            let span = mac.path.segments[0].ident.span();
            self.report(cx, span, "a test for single agents' paths");
        }
    }
}

/// The pattern of a `matches!`.
struct Tested(Pat);

impl Parse for Tested {
    fn parse(input: ParseStream) -> syn::Result<Tested> {
        input.parse::<Expr>()?;
        input.parse::<syn::Token![,]>()?;
        let pat = Pat::parse_multi_with_leading_vert(input)?;
        input.parse::<proc_macro2::TokenStream>()?;
        Ok(Tested(pat))
    }
}

/// What a pattern is part of.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Match,
    Check,
}

/// Whether `pat` names a variant of an enum the rule covers where it is part of `of`.
fn names(cx: &Cx, pat: &Pat, of: Of) -> bool {
    let named = |path: &syn::Path| covered(cx, path, of);
    match pat {
        Pat::Path(path) => named(&path.path),
        Pat::TupleStruct(tuple) => named(&tuple.path) || tuple.elems.iter().any(|pat| names(cx, pat, of)),
        Pat::Struct(fields) => named(&fields.path) || fields.fields.iter().any(|field| names(cx, &field.pat, of)),
        Pat::Ident(ident) => ident.subpat.as_ref().is_some_and(|(_, pat)| names(cx, pat, of)),
        _ => inner(pat).into_iter().any(|pat| names(cx, pat, of)),
    }
}

/// Whether `path` is a variant of an enum the rule covers where it is part of `of`.
fn covered(cx: &Cx, path: &syn::Path, of: Of) -> bool {
    let resolved = cx.resolve(path);
    let [.., owner, _] = resolved.as_slice() else {
        return false;
    };
    let sessions = cx.source.relative.starts_with(SESSIONS);
    owner == KIND || sessions && (owner == INNER || of == Of::Match && STARTS.contains(&owner.as_str()))
}

/// Whether `pat`, which no guard limits, takes every value, or every one of the shape it opens, such as `Some(_)`.
fn takes_all(pat: &Pat) -> bool {
    match pat {
        Pat::Wild(_) | Pat::Rest(_) => true,
        Pat::Ident(ident) => match &ident.subpat {
            Some((_, pat)) => takes_all(pat),
            // A constant or an imported variant such as `None` parses as a name, too.
            None => ident.ident.to_string().starts_with(|first: char| !first.is_uppercase()),
        },
        Pat::Or(any) => any.cases.iter().any(takes_all),
        Pat::TupleStruct(tuple) => tuple.path.is_ident("Some") && tuple.elems.iter().all(takes_all),
        Pat::Tuple(_) | Pat::Paren(_) | Pat::Reference(_) => inner(pat).into_iter().all(takes_all),
        _ => false,
    }
}

/// The patterns directly in `pat`, which names nothing itself.
fn inner(pat: &Pat) -> Vec<&Pat> {
    match pat {
        Pat::Or(any) => any.cases.iter().collect(),
        Pat::Tuple(tuple) => tuple.elems.iter().collect(),
        Pat::Slice(slice) => slice.elems.iter().collect(),
        Pat::Paren(paren) => vec![&paren.pat],
        Pat::Reference(reference) => vec![&reference.pat],
        Pat::Guard(guarded) => vec![&guarded.pat],
        _ => Vec::new(),
    }
}

/// Whether `expr` is a path of [`KIND`], or `Some` of one.
fn is_kind(cx: &Cx, expr: &Expr) -> bool {
    match expr {
        Expr::Path(path) => covered(cx, &path.path, Of::Check),
        Expr::Call(call) => call.args.iter().any(|arg| is_kind(cx, arg)),
        Expr::Reference(reference) => is_kind(cx, &reference.expr),
        Expr::Paren(paren) => is_kind(cx, &paren.expr),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    fn lines(krate: &str, code: &str) -> Vec<String> {
        let (root, file) = (format!("crates/{krate}/src/lib.rs"), format!("crates/{krate}/src/a.rs"));
        let ws = snippets(&[(&root, "mod a;\n"), (&file, code)]);
        let mut hooks = Paths::default();
        walk(ws.file(&file).unwrap(), Some(&ws.index), &mut hooks);
        (hooks.problems.iter())
            .map(|problem| problem.split(':').nth(1).unwrap().to_owned())
            .collect()
    }

    #[test]
    fn a_match_over_the_paths_lists_each_of_them() {
        let code = "use ide_session::PathKind;\nfn f() {\n    match k { PathKind::Codex => 1,\n        _ => 2 };\n    \
                    match k { Some(PathKind::Codex | PathKind::Acp) => 1,\n        Some(other) => 2, None => 3 };\n    \
                    match k { PathKind::Codex => 1,\n        rest @ _ => 2 };\n    \
                    match k { PathKind::Codex if on => 1, PathKind::Codex => 2, PathKind::Acp => 3 };\n    \
                    match (a, k) { (Agent::Claude, _) => 1, (_, Some(PathKind::Acp)) => 2, (_, None) => 3 };\n    \
                    match other { Some(1) => 1, _ => 2 };\n}\n";
        assert_eq!(lines("ide-x", code), ["4", "6", "8"]);
    }

    #[test]
    fn single_paths_are_asked_for_by_what_they_can() {
        let code = "use ide_session::PathKind;\nfn f() {\n    matches!(k, Some(PathKind::Codex | PathKind::Acp));\n    \
                    k == PathKind::Acp;\n    Some(ide_session::PathKind::Acp) != k;\n    \
                    if let PathKind::Acp = k {}\n    let PathKind::Acp = k else { return };\n    \
                    matches!(k, Some(1) if PathKind::Acp.traits().reverts);\n    start(PathKind::Acp);\n    k == other;\n}\n\
                    #[cfg(test)]\nmod tests {\n    fn t() { k == PathKind::Acp; }\n}\n";
        assert_eq!(lines("ide-x", code), ["3", "4", "5", "6", "7"]);
    }

    #[test]
    fn the_sessions_crate_lists_its_own_enums_by_path_as_well() {
        let code = "fn f() {\n    match i { Inner::Codex(s) => 1,\n        _ => 2 };\n    \
                    if let Inner::Codex(s) = i {}\n    match p { AgentPath::Codex { exe, .. } => 1,\n        _ => 2 };\n    \
                    if let AgentPath::Claude { rewind, .. } = p {}\n}\n";
        assert_eq!(lines("ide-session", code), ["3", "4", "6"]);
        assert!(lines("ide-x", code).is_empty());
    }
}
