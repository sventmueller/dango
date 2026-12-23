//! The ratchet (E508) on errors that vanish in production code of `crates/` and `src/`: `.unwrap_or_default()`,
//! `.unwrap_or(..)` and `.ok()` on a call that returns a `Result`, after which "could not be read" looks like "there is
//! nothing". Without types it knows such a call by `std::fs`, the parsers of whole files and child processes, and by
//! the workspace's own functions, whose signatures it reads; a method counts only when every function of its name
//! returns a `Result`. An error that `map_err`, `inspect_err` or `or_else` looks at first is not silent. What has a
//! natural answer without the value stays out: `str::parse`, `serde_json::from_value` of an optional field, a path that
//! stays as written where `canonicalize` finds nothing, and an offset outside a text.

use std::collections::{BTreeMap, BTreeSet};

use syn::{Expr, Item, ReturnType, Signature, TraitItem, Type};

use crate::source::{Build, Cx, Hooks, Workspace, name, walk};

/// The methods that drop the error of a `Result`; `Option` has all but `ok` too.
const SWALLOWS: [&str; 3] = ["unwrap_or_default", "unwrap_or", "ok"];

/// The adapters of `Result` that carry its error on unseen.
const CARRIES: [&str; 5] = ["map", "and_then", "as_ref", "as_deref", "copied"];

/// The functions that parse a whole text, by the last two segments of their path.
const PARSERS: [[&str; 2]; 5] = [
    ["serde_json", "from_str"],
    ["serde_json", "from_slice"],
    ["serde_json", "from_reader"],
    ["toml", "from_str"],
    ["plist", "from_bytes"],
];

/// The methods without arguments of the standard library's paths, commands and child processes that return a `Result`.
const FALLIBLE: [&str; 10] = [
    "metadata",
    "symlink_metadata",
    "read_dir",
    "read_link",
    "try_exists",
    "output",
    "spawn",
    "wait",
    "try_wait",
    "wait_with_output",
];

/// The functions whose error says only that there is no such place, in a text or on the disk.
const PLACES: [&str; 5] = ["canonicalize", "utf16_to_byte", "byte_to_utf16", "offset", "lsp_offset"];

/// Method names that collections, iterators and cells have as well, where they return no `Result`.
const COMMON: [&str; 14] = [
    "get", "take", "next", "first", "last", "find", "insert", "remove", "pop", "position", "max", "min", "get_mut",
    "replace",
];

/// The swallowed errors in the production code of `crates/` and `src/`, by crate folder.
pub(super) fn count(ws: &Workspace) -> BTreeMap<String, usize> {
    let signatures = Signatures::of(ws);
    let mut found = BTreeMap::new();
    for source in ws.files.iter().filter(|source| source.place.is_some()) {
        let Some(owner) = super::string_errors::owner(&source.relative) else {
            continue;
        };
        let mut hooks = Swallowed {
            signatures: &signatures,
            found: 0,
        };
        walk(source, Some(&ws.index), &mut hooks);
        if hooks.found > 0 {
            *found.entry(owner).or_default() += hooks.found;
        }
    }
    found
}

/// What the workspace's functions return, as far as their names and paths tell.
#[derive(Default)]
struct Signatures {
    /// The functions that return a `Result`, by crate root and path from `crate`.
    results: BTreeSet<(String, Vec<String>)>,
    /// The names of functions that return a `Result`, and those of functions that return something else.
    named: BTreeSet<String>,
    otherwise: BTreeSet<String>,
}

impl Signatures {
    fn of(ws: &Workspace) -> Signatures {
        let mut signatures = Signatures::default();
        for source in ws.files.iter().filter(|source| source.build == Build::Production) {
            walk(source, Some(&ws.index), &mut signatures);
        }
        signatures
    }

    fn note(&mut self, signature: &Signature) {
        let names = if returns_result(signature) {
            &mut self.named
        } else {
            &mut self.otherwise
        };
        names.insert(name(&signature.ident));
    }

    /// Whether every function of the workspace called `name` returns a `Result`.
    fn always(&self, name: &str) -> bool {
        self.named.contains(name) && !self.otherwise.contains(name)
    }
}

impl Hooks for Signatures {
    fn item(&mut self, cx: &Cx, item: &Item) {
        let Item::Trait(declared) = item else { return };
        if cx.build() != Build::Production {
            return;
        }
        for item in &declared.items {
            if let TraitItem::Fn(function) = item {
                self.note(&function.sig);
            }
        }
    }

    fn function(&mut self, cx: &Cx, signature: &Signature, _body: &syn::Block) {
        if cx.build() != Build::Production {
            return;
        }
        self.note(signature);
        if returns_result(signature)
            && let (Some(krate), Some(path)) = (cx.krate(), cx.function())
        {
            self.results.insert((krate.to_string(), path.to_vec()));
        }
    }
}

fn returns_result(signature: &Signature) -> bool {
    let ReturnType::Type(_, ty) = &signature.output else {
        return false;
    };
    matches!(&**ty, Type::Path(path) if path.path.segments.last().is_some_and(|last| last.ident == "Result"))
}

/// How many errors a file swallows.
struct Swallowed<'s> {
    signatures: &'s Signatures,
    found: usize,
}

impl Hooks for Swallowed<'_> {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        let Expr::MethodCall(call) = expr else { return };
        if cx.build() == Build::Production
            && SWALLOWS.iter().any(|swallow| call.method == swallow)
            && self.is_result(cx, &call.receiver)
        {
            self.found += 1;
        }
    }
}

impl Swallowed<'_> {
    /// Whether `expr` is a call that returns a `Result`, or one whose adapters hand its error on.
    fn is_result(&self, cx: &Cx, expr: &Expr) -> bool {
        match expr {
            Expr::Paren(inner) => self.is_result(cx, &inner.expr),
            Expr::MethodCall(call) => {
                let method = name(&call.method);
                if CARRIES.contains(&method.as_str()) {
                    return self.is_result(cx, &call.receiver);
                }
                if PLACES.contains(&method.as_str()) {
                    return false;
                }
                (call.args.is_empty() && FALLIBLE.contains(&method.as_str()))
                    || (!COMMON.contains(&method.as_str()) && self.signatures.always(&method))
            }
            Expr::Call(call) => {
                let Expr::Path(function) = &*call.func else {
                    return false;
                };
                self.is_fallible(cx, &cx.resolve(&function.path))
            }
            _ => false,
        }
    }

    fn is_fallible(&self, cx: &Cx, path: &[String]) -> bool {
        let segments: Vec<&str> = path.iter().map(String::as_str).collect();
        match segments.as_slice() {
            [.., function] if PLACES.contains(function) => false,
            ["std", "fs", ..] => true,
            ["crate", ..] => cx
                .krate()
                .is_some_and(|krate| self.signatures.results.contains(&(krate.to_string(), path.to_vec()))),
            [.., owner, function] if PARSERS.contains(&[*owner, *function]) => true,
            [krate, .., function] if krate.starts_with("ide_") => self.signatures.always(function),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    fn found(code: &str) -> usize {
        let other = "pub fn load(p: &Path) -> io::Result<Vec<u8>> { todo() }\npub fn name() -> Option<u8> { todo() }\n\
                     pub struct S;\nimpl S {\n    pub fn fetch(&self) -> Result<u8, E> { todo() }\n    \
                     pub fn get(&self) -> Result<u8, E> { todo() }\n    pub fn mixed(&self) -> Result<u8, E> { todo() \
                     }\n}\npub trait T {\n    fn mixed(&self) -> Option<u8>;\n    fn asked(&self) -> Result<u8, E>;\n}\n";
        let ws = snippets(&[
            ("src/main.rs", "mod a;\n"),
            ("src/a.rs", code),
            ("crates/ide-x/src/lib.rs", other),
        ]);
        count(&ws).get("src").copied().unwrap_or(0)
    }

    #[test]
    fn a_dropped_error_of_the_standard_library_counts_however_it_is_named() {
        let code = "use std::fs::{self, read as load};\nfn f() {\n    fs::read(p).unwrap_or_default();\n    \
                    load(p).ok();\n    std::fs::File::open(p).map(|f| g(f)).unwrap_or(d);\n    \
                    path.metadata().ok();\n    command.output().ok();\n    \
                    serde_json::from_slice::<V>(&b).unwrap_or_default();\n}\n";
        assert_eq!(found(code), 6);
    }

    #[test]
    fn a_dropped_error_of_the_workspaces_own_functions_counts() {
        let code = "fn read() -> Result<u8, E> { todo() }\nfn f(s: &S) {\n    read().unwrap_or_default();\n    \
                    self::read().ok();\n    ide_x::load(p).unwrap_or_default();\n    s.fetch().unwrap_or(0);\n    \
                    s.asked().ok();\n}\n";
        assert_eq!(found(code), 5);
    }

    #[test]
    fn an_option_a_seen_error_and_an_ambiguous_name_pass() {
        let code = "fn read() -> Result<u8, E> { todo() }\nfn maybe() -> Option<u8> { todo() }\nfn f(s: &S) {\n    \
                    maybe().unwrap_or_default();\n    ide_x::name().unwrap_or(1);\n    map.get(k).unwrap_or_default();\n    \
                    s.mixed().unwrap_or_default();\n    read().inspect_err(|e| report(e)).unwrap_or_default();\n    \
                    read().map_err(told).ok();\n    text.parse::<u8>().ok();\n    \
                    fs::canonicalize(p).unwrap_or(p);\n    \
                    serde_json::from_value::<u8>(v).unwrap_or_default();\n    read()?;\n}\n";
        assert_eq!(found(code), 0);
    }

    #[test]
    fn tests_the_self_test_and_xtask_are_left_out() {
        let code = "#[cfg(test)]\nmod tests {\n    fn t() { std::fs::read(p).ok(); }\n}\n\
                    #[cfg(feature = \"selftest\")]\nfn hook() { std::fs::read(p).ok(); }\n";
        assert_eq!(found(code), 0);
        let ws = snippets(&[("xtask/src/main.rs", "fn f() { std::fs::read(p).ok(); }\n")]);
        assert!(count(&ws).is_empty());
    }
}
