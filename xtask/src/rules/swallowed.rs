//! The ratchet (E508) on errors that vanish in production code of `crates/` and `src/`: `.unwrap_or_default()`,
//! `.unwrap_or(..)` and `.ok()` on a call that returns a `Result`, after which "could not be read" looks like "there is
//! nothing". Without types it knows such a call by `std::fs`, the parsers of whole files and child processes, and by
//! the workspace's own functions, whose signatures it reads; a method counts only when every function of its name
//! returns a `Result`. An error that `map_err`, `inspect_err` or `or_else` looks at first is not silent. What has a
//! natural answer without the value stays out: `str::parse`, `serde_json::from_value` of an optional field, a path that
//! stays as written where `canonicalize` finds nothing, and an offset outside a text.
//!
//! The same calls count, each group of forms with a ratchet of its own (E530), where a pattern takes only the `Ok`
//! and the other branch says nothing (`branches`), where `is_ok`, `is_err` or `is_ok_and` keeps only whether it went
//! well, and where `let _ =` throws the whole `Result` away.

mod branches;

use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::LineColumn;
use syn::{Expr, Item, Pat, ReturnType, Signature, TraitItem, Type};

use crate::source::{Build, Cx, Hooks, Workspace, line, name, walk};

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

/// The methods and functions that ask about a path as `Path::exists` does, whose failure means that nothing is there; to
/// ask them only whether it went well is that same question.
const ASKING: [&str; 2] = ["metadata", "symlink_metadata"];

/// The functions that remove a file or folder, where `let _ =` says that it may be gone already or stay behind.
const REMOVING: [&str; 3] = ["remove_file", "remove_dir", "remove_dir_all"];

/// The functions whose error says only that there is no such place, in a text or on the disk.
const PLACES: [&str; 5] = ["canonicalize", "utf16_to_byte", "byte_to_utf16", "offset", "lsp_offset"];

/// Method names that collections, iterators and cells have as well, where they return no `Result`.
const COMMON: [&str; 14] = [
    "get", "take", "next", "first", "last", "find", "insert", "remove", "pop", "position", "max", "min", "get_mut",
    "replace",
];

/// The methods that keep only whether a call went well.
const TESTS: [&str; 3] = ["is_ok", "is_err", "is_ok_and"];

/// How an error is dropped, each held by a ratchet of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Form {
    /// `unwrap_or_default`, `unwrap_or` or `ok`.
    Default,
    /// `let Ok(..) = .. else`, `if let Ok(..)`, `while let Ok(..)` or `Err(_) =>` whose other branch says nothing.
    Branch,
    /// `is_ok`, `is_err` or `is_ok_and` where neither branch on it says anything.
    Test,
    /// `let _ = ..` or `_ = ..`.
    Discard,
}

/// A dropped error, by its file and line.
pub(super) struct Place {
    pub(super) form: Form,
    /// The crate folder, `src` for the app.
    pub(super) owner: String,
    pub(super) file: String,
    pub(super) line: usize,
}

/// How many of `places` have the form `form`, by crate folder.
pub(super) fn count(places: &[Place], form: Form) -> BTreeMap<String, usize> {
    let mut count = BTreeMap::new();
    for place in places.iter().filter(|place| place.form == form) {
        *count.entry(place.owner.clone()).or_default() += 1;
    }
    count
}

/// The swallowed errors in the production code of `crates/` and `src/`.
pub(super) fn find(ws: &Workspace) -> Vec<Place> {
    let signatures = Signatures::of(ws);
    let mut found = Vec::new();
    for source in ws.files.iter().filter(|source| source.place.is_some()) {
        let Some(owner) = super::string_errors::owner(&source.relative) else {
            continue;
        };
        let mut hooks = Swallowed {
            signatures: &signatures,
            found: Vec::new(),
            told: Vec::new(),
        };
        walk(source, Some(&ws.index), &mut hooks);
        found.extend(hooks.found.into_iter().map(|(form, line)| Place {
            form,
            owner: owner.clone(),
            file: source.relative.clone(),
            line,
        }));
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

/// The errors a file swallows, each with its line.
struct Swallowed<'s> {
    signatures: &'s Signatures,
    found: Vec<(Form, usize)>,
    /// Where the conditions start whose branches tell of the failure.
    told: Vec<LineColumn>,
}

impl Hooks for Swallowed<'_> {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        if cx.build() != Build::Production {
            return;
        }
        match expr {
            Expr::MethodCall(call) => {
                let form = if SWALLOWS.iter().any(|swallow| call.method == swallow) {
                    Form::Default
                } else if TESTS.iter().any(|test| call.method == test)
                    && !self.told.contains(&call.method.span().start())
                {
                    Form::Test
                } else {
                    return;
                };
                let asks = form == Form::Test && calls(&call.receiver, &ASKING);
                if !asks && self.is_result(cx, &call.receiver) {
                    self.found.push((form, line(call.method.span())));
                }
            }
            Expr::If(branch) => {
                let other = branch.else_branch.as_ref().map(|(_, other)| &**other);
                if other.is_some_and(branches::tells) || branches::block_tells(&branch.then_branch) {
                    self.told.extend(branches::tests(&branch.cond));
                }
                if !other.is_some_and(branches::tells) {
                    self.branch_on(cx, &branch.cond);
                }
            }
            Expr::While(repeated) => self.branch_on(cx, &repeated.cond),
            Expr::Match(choice) => {
                if self.is_result(cx, &choice.expr)
                    && let Some(at) = branches::silent_arm(choice)
                {
                    self.found.push((Form::Branch, at));
                }
            }
            Expr::Assign(assigned)
                if matches!(&*assigned.left, Expr::Infer(_))
                    && !calls(&assigned.right, &REMOVING)
                    && self.is_result(cx, &assigned.right) =>
            {
                self.found.push((Form::Discard, line(assigned.eq_token.spans[0])));
            }
            _ => {}
        }
    }

    fn local(&mut self, cx: &Cx, local: &syn::Local) {
        let Some(init) = &local.init else { return };
        if cx.build() != Build::Production || !self.is_result(cx, &init.expr) {
            return;
        }
        let at = line(local.let_token.span);
        match (&local.pat, &init.diverge) {
            (Pat::Wild(_), None) if !calls(&init.expr, &REMOVING) => self.found.push((Form::Discard, at)),
            (pat, Some((_, other))) if branches::takes_ok(pat) && !branches::tells(other) => {
                self.found.push((Form::Branch, at));
            }
            _ => {}
        }
    }
}

/// Whether `expr` calls a method or function of one of `names`.
fn calls(expr: &Expr, names: &[&str]) -> bool {
    match expr {
        Expr::MethodCall(call) => names.iter().any(|name| call.method == name),
        Expr::Call(call) => matches!(&*call.func, Expr::Path(function)
            if function.path.segments.last().is_some_and(|last| names.iter().any(|name| last.ident == name))),
        _ => false,
    }
}

impl Swallowed<'_> {
    /// Notes each `let Ok(..) = ..` of the condition `cond`, whose other branch says nothing.
    fn branch_on(&mut self, cx: &Cx, cond: &Expr) {
        for tried in branches::lets(cond) {
            if branches::takes_ok(&tried.pat) && self.is_result(cx, &tried.expr) {
                self.found.push((Form::Branch, line(tried.let_token.span)));
            }
        }
    }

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
        counted(code, Form::Default)
    }

    fn counted(code: &str, form: Form) -> usize {
        let other = "pub fn load(p: &Path) -> io::Result<Vec<u8>> { todo() }\npub fn name() -> Option<u8> { todo() }\n\
                     pub struct S;\nimpl S {\n    pub fn fetch(&self) -> Result<u8, E> { todo() }\n    \
                     pub fn get(&self) -> Result<u8, E> { todo() }\n    pub fn mixed(&self) -> Result<u8, E> { todo() \
                     }\n}\npub trait T {\n    fn mixed(&self) -> Option<u8>;\n    fn asked(&self) -> Result<u8, E>;\n}\n";
        let ws = snippets(&[
            ("src/main.rs", "mod a;\n"),
            ("src/a.rs", code),
            ("crates/ide-x/src/lib.rs", other),
        ]);
        count(&find(&ws), form).get("src").copied().unwrap_or(0)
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
        assert!(find(&ws).is_empty());
    }

    #[test]
    fn a_branch_that_takes_only_the_value_counts() {
        let code = "fn read() -> Result<u8, E> { todo() }\nfn f() {\n    \
                    let Ok(a) = fs::read(p) else { return };\n    \
                    let Ok(Some(b)) = read() else { return None };\n    \
                    if let Ok(c) = std::fs::read(p) { go(c); }\n    \
                    if ready && let Ok(d) = read() { go(d); } else { go(0); }\n    \
                    while let Ok(e) = read() { go(e); }\n    \
                    match read() { Ok(g) => go(g), Err(_) => 0 };\n    \
                    match read() { Ok(g) => go(g), _ => 0 };\n    \
                    match read() { Ok(None) | Err(_) => 0, Ok(g) => go(g) };\n}\nuse std::fs;\n";
        assert_eq!(counted(code, Form::Branch), 8);
    }

    #[test]
    fn a_branch_that_tells_looks_at_the_error_or_is_no_result_passes() {
        let code = "fn read() -> Result<u8, E> { todo() }\nfn maybe() -> Option<u8> { todo() }\nfn f() {\n    \
                    let Ok(a) = read() else { return Err(E::Gone) };\n    \
                    let Ok(a) = read() else { report(\"x\", \"y\"); return };\n    \
                    let Some(b) = maybe() else { return };\n    \
                    let Ok(n) = text.parse::<u8>() else { return };\n    \
                    if let Ok(c) = read() { go(c); } else { self.failed(); }\n    \
                    if let Err(e) = read() { go(e); }\n    \
                    match read() { Ok(g) => go(g), Err(e) => told(e) };\n    \
                    match read() { Ok(g) => go(g), Err(_) => State::Failed };\n    \
                    match maybe() { Some(g) => go(g), _ => 0 };\n    \
                    match read() { Err(e) if gone(&e) => 0, Ok(g) => go(g), Err(_) => 1 };\n    \
                    let Ok(h) = read() else { return Read::Unknown };\n}\n";
        assert_eq!(counted(code, Form::Branch), 0);
    }

    #[test]
    fn a_test_that_keeps_only_whether_it_went_well_counts_unless_a_branch_tells() {
        let code = "fn read() -> Result<u8, E> { todo() }\nfn f() -> bool {\n    let a = read().is_ok();\n    \
                    if read().is_err() { return false; }\n    std::fs::read(p).is_ok_and(|b| b.is_empty())\n}\n";
        assert_eq!(counted(code, Form::Test), 3);
        let told = "fn read() -> Result<u8, E> { todo() }\nfn f() {\n    \
                    if on && read().is_err() { report(\"x\", \"y\"); }\n    \
                    if read().is_ok() { go(); } else { self.failed(); }\n    \
                    if read().is_err_and(|e| gone(e)) { go(); }\n    if map.is_ok() { go(); }\n    \
                    p.metadata().is_ok_and(|m| m.is_file());\n    std::fs::symlink_metadata(p).is_err();\n}\n";
        assert_eq!(counted(told, Form::Test), 0);
    }

    #[test]
    fn a_result_thrown_away_counts_and_another_value_does_not() {
        let code = "fn read() -> Result<u8, E> { todo() }\nfn maybe() -> Option<u8> { todo() }\nfn f() {\n    \
                    let _ = std::fs::rename(p, q);\n    _ = read();\n    let _ = maybe();\n    let _guard = read();\n    \
                    let _ = sender.send(1);\n    let _ = std::fs::remove_dir_all(p);\n}\n";
        assert_eq!(counted(code, Form::Discard), 2);
    }
}
