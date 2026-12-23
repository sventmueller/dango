//! Which top-level modules of a crate name which others, read from the syntax trees: every path in the product's code
//! and every `use`, followed through renames, globs and re-exports to the module that declares what it names. A method
//! call names no module and leaves no edge.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use proc_macro2::{LineColumn, Spacing, TokenStream, TokenTree};
use syn::spanned::Spanned as _;
use syn::visit::{self, Visit};
use syn::{Expr, Item, UseTree, Visibility};

use crate::source::{Build, Cx, Hooks, Source, Workspace, line, name, walk};

/// The node of the crate root, which holds what `lib.rs` or `main.rs` declares itself.
pub(super) const ROOT: &str = "crate";

/// Where one module names another: file and line, with the path it names there.
pub(super) type Places = BTreeMap<(String, usize), String>;

/// The top-level modules of one crate and which names which.
#[derive(Default)]
pub(super) struct Deps {
    modules: BTreeSet<String>,
    /// The `macro_rules!` of the crate by name, with the top-level module that defines them.
    macros: BTreeMap<String, String>,
    names: Vec<Named>,
}

/// A path in the code of a module that may lead to another.
struct Named {
    from: String,
    at: (String, usize),
    /// The path from `crate`, or as written when it leads out of the crate or to a macro.
    path: Vec<String>,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// A path in code: one that ends at a module is a local variable or a visibility.
    Path,
    /// A `use` or the front of a longer path, which may end at a module.
    Module,
    Macro,
}

impl Deps {
    /// The edges between different modules with the places that make them.
    pub(super) fn edges(&self) -> BTreeMap<(String, String), Places> {
        let mut edges: BTreeMap<(String, String), Places> = BTreeMap::new();
        for named in &self.names {
            if let Some(to) = self.target(named)
                && to != named.from
            {
                edges
                    .entry((named.from.clone(), to.to_string()))
                    .or_default()
                    .entry(named.at.clone())
                    .or_insert_with(|| named.path.join("::"));
            }
        }
        edges
    }

    fn target(&self, named: &Named) -> Option<&str> {
        let path: Vec<&str> = named.path.iter().map(String::as_str).collect();
        let defined = |name: &str| self.macros.get(name).map(String::as_str);
        match path.as_slice() {
            ["crate", module, rest @ ..] if named.kind != Kind::Macro || !rest.is_empty() => {
                match self.modules.get(*module) {
                    Some(_) if rest.is_empty() && named.kind == Kind::Path => None,
                    Some(module) => Some(module),
                    // An exported macro is named from the root wherever its module is.
                    None => Some(defined(module).filter(|_| named.kind == Kind::Module).unwrap_or(ROOT)),
                }
            }
            ["crate", name] => Some(defined(name).unwrap_or(ROOT)),
            [name] if named.kind != Kind::Path => defined(name),
            _ => None,
        }
    }
}

/// The dependencies of every crate in `ws` by its root file, of the files `keep` lets through.
pub(super) fn read(ws: &Workspace, keep: impl Fn(&Source) -> bool) -> BTreeMap<String, Deps> {
    let mut reader = Reader::default();
    for source in &ws.files {
        if source.build == Build::Production && source.place.is_some() && keep(source) {
            walk(source, Some(&ws.index), &mut reader);
        }
    }
    reader.crates
}

#[derive(Default)]
struct Reader {
    crates: BTreeMap<String, Deps>,
    /// Where the path of the last macro call starts, which the walk hands to `path` as well.
    macro_at: Option<LineColumn>,
    /// The names each function binds, by its path: used alone they are no item, even one a glob brings in.
    locals: HashMap<Vec<String>, HashSet<String>>,
}

impl Reader {
    fn named(&mut self, cx: &Cx, names: &[String], at: usize, kind: Kind) {
        if let Some(krate) = cx.krate() {
            let named = Named {
                from: top(cx),
                at: (cx.source.relative.clone(), at),
                path: cx.resolve_names(names),
                kind,
            };
            self.crates.entry(krate.to_string()).or_default().names.push(named);
        }
    }

    fn is_local(&self, cx: &Cx, names: &[String]) -> bool {
        let bound = cx.function().and_then(|function| self.locals.get(function));
        matches!(names, [name] if bound.is_some_and(|bound| bound.contains(name)))
    }

    fn used(&mut self, cx: &Cx, prefix: &[String], tree: &UseTree) {
        let below = |ident: &syn::Ident| {
            let mut path = prefix.to_vec();
            if ident != "self" || prefix.is_empty() {
                path.push(name(ident));
            }
            path
        };
        match tree {
            UseTree::Path(path) => self.used(cx, &below(&path.ident), &path.tree),
            UseTree::Name(leaf) => self.named(cx, &below(&leaf.ident), line(leaf.ident.span()), Kind::Module),
            UseTree::Rename(leaf) => self.named(cx, &below(&leaf.ident), line(leaf.ident.span()), Kind::Module),
            // What a glob of the root brings in is counted where it is named, as most of it is the root's own imports.
            UseTree::Glob(glob) => {
                if cx.resolve_names(prefix) != [ROOT] {
                    self.named(cx, prefix, line(glob.star_token.spans[0]), Kind::Module);
                }
            }
            UseTree::Group(group) => {
                for tree in &group.items {
                    self.used(cx, prefix, tree);
                }
            }
        }
    }
}

impl Hooks for Reader {
    fn item(&mut self, cx: &Cx, item: &Item) {
        let (Some(krate), Build::Production) = (cx.krate(), cx.build()) else {
            return;
        };
        match item {
            Item::Mod(module) if cx.module().is_empty() && cx.function().is_none() => {
                let deps = self.crates.entry(krate.to_string()).or_default();
                deps.modules.insert(name(&module.ident));
            }
            Item::Macro(definition) => {
                if let Some(ident) = &definition.ident {
                    let deps = self.crates.entry(krate.to_string()).or_default();
                    deps.macros.insert(name(ident), top(cx));
                }
            }
            Item::Use(declaration) => {
                // The root's re-exports are the crate's front, not something the root needs.
                let front = cx.module().is_empty() && !matches!(declaration.vis, Visibility::Inherited);
                if declaration.leading_colon.is_none() && !front {
                    self.used(cx, &[], &declaration.tree);
                }
            }
            _ => {}
        }
    }

    fn path(&mut self, cx: &Cx, path: &syn::Path) {
        let Some(first) = path.segments.first() else { return };
        let start = first.ident.span().start();
        if cx.build() != Build::Production || path.leading_colon.is_some() || self.macro_at == Some(start) {
            return;
        }
        let names = names(path);
        if names.len() > 1 || !self.is_local(cx, &names) {
            self.named(cx, &names, start.line, Kind::Path);
        }
    }

    fn function(&mut self, cx: &Cx, signature: &syn::Signature, body: &syn::Block) {
        let mut bound = Bound::default();
        bound.visit_signature(signature);
        bound.visit_block(body);
        if let Some(function) = cx.function() {
            self.locals.insert(function.to_vec(), bound.0);
        }
    }

    /// A call names a function even where a local has its name, as in `let list = list()`.
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        if let Expr::Call(call) = expr
            && let Expr::Path(called) = &*call.func
            && called.path.leading_colon.is_none()
            && cx.build() == Build::Production
        {
            let names = names(&called.path);
            if self.is_local(cx, &names) {
                self.named(cx, &names, line(called.path.span()), Kind::Path);
            }
        }
    }

    fn mac(&mut self, cx: &Cx, mac: &syn::Macro) {
        if cx.build() != Build::Production {
            return;
        }
        if let Some(first) = mac.path.segments.first() {
            let start = first.ident.span().start();
            self.macro_at = Some(start);
            self.named(cx, &names(&mac.path), start.line, Kind::Macro);
        }
        for (names, at, kind) in paths(mac.tokens.clone()) {
            self.named(cx, &names, at, kind);
        }
    }
}

/// The names that patterns bind; one with a capital is a constant or a unit struct the pattern compares with.
#[derive(Default)]
struct Bound(HashSet<String>);

impl<'ast> Visit<'ast> for Bound {
    fn visit_pat_ident(&mut self, pattern: &'ast syn::PatIdent) {
        let name = name(&pattern.ident);
        if !name.starts_with(char::is_uppercase) {
            self.0.insert(name);
        }
        visit::visit_pat_ident(self, pattern);
    }
}

fn names(path: &syn::Path) -> Vec<String> {
    path.segments.iter().map(|segment| name(&segment.ident)).collect()
}

/// The top-level module the walk is in.
fn top(cx: &Cx) -> String {
    cx.module().first().cloned().unwrap_or_else(|| ROOT.to_string())
}

/// The paths of two names and more in the tokens of a macro, many of which do not parse as Rust, with their lines.
fn paths(tokens: TokenStream) -> Vec<(Vec<String>, usize, Kind)> {
    let mut found = Vec::new();
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    let colons = |at: usize| {
        matches!(
            (tokens.get(at), tokens.get(at + 1)),
            (Some(TokenTree::Punct(a)), Some(TokenTree::Punct(b)))
                if a.as_char() == ':' && a.spacing() == Spacing::Joint && b.as_char() == ':'
        )
    };
    let mut at = 0;
    while at < tokens.len() {
        match &tokens[at] {
            TokenTree::Group(group) => found.extend(paths(group.stream())),
            TokenTree::Ident(first) => {
                let continued = at >= 2 && colons(at - 2);
                let variable =
                    at >= 1 && matches!(&tokens[at - 1], TokenTree::Punct(p) if p.as_char() == '$') && first != "crate";
                let mut names = vec![name(first)];
                while colons(at + 1)
                    && let Some(TokenTree::Ident(next)) = tokens.get(at + 3)
                {
                    names.push(name(next));
                    at += 3;
                }
                let kind = if colons(at + 1) { Kind::Module } else { Kind::Path };
                if !continued && !variable && names.len() > 1 {
                    found.push((names, line(first.span()), kind));
                }
            }
            _ => {}
        }
        at += 1;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    /// The edges of the crate `x` with these files below its `src`, as `a>b`.
    fn edges(files: &[(&str, &str)]) -> Vec<String> {
        let files: Vec<(String, &str)> = files
            .iter()
            .map(|(path, code)| (format!("crates/x/src/{path}"), *code))
            .collect();
        let files: Vec<(&str, &str)> = files.iter().map(|(path, code)| (path.as_str(), *code)).collect();
        read(&snippets(&files), |_| true)
            .values()
            .flat_map(Deps::edges)
            .map(|((from, to), _)| format!("{from}>{to}"))
            .collect()
    }

    const LIB: (&str, &str) = ("lib.rs", "mod a;\nmod b;\nmod c;\n");

    #[test]
    fn a_rename_leads_to_the_module_behind_it() {
        let a = "use crate::b as other;\nfn f() { other::g(); }\n";
        assert_eq!(edges(&[LIB, ("a.rs", a), ("b.rs", ""), ("c.rs", "")]), ["a>b"]);
        let a = "use super::b::{self as other, T as U};\nstruct S(U);\n";
        assert_eq!(edges(&[LIB, ("a.rs", a), ("b.rs", "pub struct T;")]), ["a>b"]);
    }

    #[test]
    fn a_glob_leads_to_its_module_and_a_glob_of_the_root_to_what_is_named() {
        let b = ("b.rs", "pub struct T;\n");
        assert_eq!(edges(&[LIB, ("a.rs", "use crate::b::*;\n"), b]), ["a>b"]);
        let lib = ("lib.rs", "mod a;\nmod b;\npub(crate) use b::T;\nfn helper() {}\n");
        assert_eq!(edges(&[lib, ("a.rs", "use super::*;\nstruct S(T);\n"), b]), ["a>b"]);
        assert_eq!(
            edges(&[lib, ("a.rs", "use super::*;\nfn f() { helper(); }\n"), b]),
            ["a>crate"]
        );
    }

    #[test]
    fn nested_modules_belong_to_their_top_module() {
        let files = [
            ("lib.rs", "mod a { pub mod inner; fn f() {} }\nmod b;\n"),
            (
                "a/inner.rs",
                "use super::super::b::deep::T;\nmod own { fn g() { super::super::f(); self::h(); } fn h() {} }\n",
            ),
            ("b.rs", "pub mod deep;\n"),
            ("b/deep.rs", "pub struct T;\nfn f(_: crate::a::inner::U) {}\n"),
        ];
        assert_eq!(edges(&files), ["a>b", "b>a"]);
    }

    #[test]
    fn a_re_export_leads_to_the_definition_and_is_an_edge_of_its_own_module_only() {
        let files = [
            ("lib.rs", "mod a;\nmod b;\nmod c;\npub use b::T;\n"),
            ("a.rs", "fn f(_: crate::T, _: crate::c::Again) {}\n"),
            ("b.rs", "pub struct T;\n"),
            ("c.rs", "pub use crate::b::T as Again;\n"),
        ];
        assert_eq!(edges(&files), ["a>b", "c>b"]);
    }

    #[test]
    fn macros_count_with_what_defines_them_and_what_they_name() {
        let b = "macro_rules! log { ($x:expr) => { $crate::c::write($x) }; }\npub(crate) use log;\n\
                 #[macro_export]\nmacro_rules! shout { () => {}; }\n";
        let c = ("c.rs", "pub fn write(_: u8) {}\npub enum E { V { x: u8 } }\n");
        for a in [
            "use crate::b::log;\nfn f() { log!(1); }\n",
            "fn f() { crate::b::log!(1); }\n",
            "fn f() { crate::shout!(); }\n",
            "use crate::shout;\n",
        ] {
            assert_eq!(edges(&[LIB, ("a.rs", a), ("b.rs", b), c]), ["a>b", "b>c"], "{a}");
        }
        for a in [
            "fn f(e: &u8) -> bool { matches!(e, crate::c::E::V { .. }) }\n",
            "fn f() { json!({ \"a\": super::c::write(1) }); }\n",
            "define! { use crate::c::{write}; => }\n",
        ] {
            assert_eq!(edges(&[LIB, ("a.rs", a), ("b.rs", ""), c]), ["a>c"], "{a}");
        }
        assert!(edges(&[LIB, ("a.rs", "fn f() { x!(::b::c, $b::c, a: b, y::b::T => ) }\n")]).is_empty());
    }

    #[test]
    fn tests_self_test_code_other_crates_locals_and_visibilities_leave_no_edge() {
        let a = "#[cfg(test)]\nuse crate::b::T;\n#[cfg(test)]\nmod tests { use crate::b::T; }\n\
                 #[cfg(feature = \"selftest\")]\nfn f() { crate::b::g(); }\nuse ::b::X;\nfn g() { std::b::h(); }\n\
                 pub(in crate::a) fn h() { #[cfg(test)] crate::b::g(); }\n";
        let lib = ("lib.rs", "mod a;\nmod b;\nfn f() { let b = 1; drop(b); }\n");
        assert!(edges(&[lib, ("a.rs", a), ("b.rs", "pub struct T;\npub fn g() {}\n")]).is_empty());
    }

    #[test]
    fn a_local_is_not_the_function_a_glob_brings_in_but_a_call_is() {
        let b = ("b.rs", "pub fn list() -> u8 { 1 }\n");
        let lib = ("lib.rs", "mod a;\nmod b;\npub use b::*;\n");
        let a = "use crate::*;\nfn f(list: u8) -> u8 { list }\n";
        assert!(edges(&[lib, ("a.rs", a), b]).is_empty());
        let a = "use crate::*;\nfn f() -> u8 { let list = list(); list }\n";
        assert_eq!(edges(&[lib, ("a.rs", a), b]), ["a>b"]);
        let a = "use crate::*;\nfn f() -> fn() -> u8 { list }\n";
        assert_eq!(edges(&[lib, ("a.rs", a), b]), ["a>b"]);
    }

    #[test]
    fn the_root_counts_for_what_it_declares_and_needs_itself() {
        let files = [
            ("lib.rs", "mod a;\nuse a::T;\npub fn helper(_: T) {}\n"),
            ("a.rs", "pub struct T;\nfn f() { crate::helper(T); }\n"),
        ];
        assert_eq!(edges(&files), ["a>crate", "crate>a"]);
    }
}
