//! The ceiling on waits in test code (E354): `eventually`, `eventually_ok`, `thread::sleep` and a receive with a
//! deadline in a loop poll or pause for a state another thread reaches some time, where a manual clock and a seeded run
//! queue (`ide_core::testing`) reach it in an order the test decides. A function of test code that waits and that test
//! code calls counts at each call rather than in its body, so a helper wrapping a poll counts as often as it is called.

use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::LineColumn;
use syn::spanned::Spanned as _;
use syn::{Expr, Item};

use crate::ceilings::Places;
use crate::source::{Build, Cx, Hooks, Workspace, line, walk};

/// The polls of `ide_core::testing`, which count by name even where their definition is not in view.
const POLLS: [&str; 3] = ["eventually", "eventually_ok", "receive_until"];
/// Receives with a deadline, which poll when a loop repeats them until the event it looks for comes.
const RECEIVES: [&str; 2] = ["recv_timeout", "recv_deadline"];

/// A function by the folder of its crate's root and its path from `crate`.
type Key = (String, Vec<String>);

/// The waits in the test code of `ws`, each counted where it happens.
pub(super) fn count(ws: &Workspace) -> Places {
    let helpers = helpers(ws);
    let mut places = Places::new();
    for source in &ws.files {
        let mut waits = Waits {
            helpers: &helpers,
            loops: Loops::default(),
            found: Vec::new(),
        };
        walk(source, Some(&ws.index), &mut waits);
        if !waits.found.is_empty() {
            places.insert(source.relative.clone(), waits.found);
        }
    }
    places
}

/// The functions of test code, other than tests, that wait themselves or call one that does.
#[derive(Default)]
struct Helpers {
    crates: BTreeMap<String, String>,
    functions: BTreeSet<Key>,
    /// The helpers test code calls, whose bodies its calls count for.
    called: BTreeSet<Key>,
}

fn helpers(ws: &Workspace) -> Helpers {
    let crates = ws
        .files
        .iter()
        .filter_map(|source| source.place.as_ref())
        .filter_map(|place| {
            let package = place.krate.strip_suffix("/src/lib.rs")?;
            let name = package.rsplit('/').next()?.replace('-', "_");
            Some((name, folder(&place.krate)))
        })
        .collect();
    let mut bodies = Bodies {
        crates,
        ..Bodies::default()
    };
    for source in &ws.files {
        bodies.loops = Loops::default();
        walk(source, Some(&ws.index), &mut bodies);
    }
    bodies.settle()
}

/// The folder of the crate root `krate`, which tells the crates of one package apart.
fn folder(krate: &str) -> String {
    krate
        .rsplit_once('/')
        .map_or_else(String::new, |(folder, _)| folder.to_string())
}

/// What an expression is to the count.
#[derive(Clone)]
enum Seen {
    /// A wait wherever it is.
    Wait,
    /// A call of a function, which waits if it is a helper.
    Function(Key),
}

fn seen(cx: &Cx, crates: &BTreeMap<String, String>, loops: &Loops, expr: &Expr) -> Option<Seen> {
    let here = || cx.krate().map(folder);
    match expr {
        Expr::Call(call) => {
            let Expr::Path(path) = &*call.func else { return None };
            let resolved = cx.resolve(&path.path);
            let last = resolved.last()?.as_str();
            if POLLS.contains(&last) || (last == "sleep" && resolved.iter().any(|segment| segment == "thread")) {
                return Some(Seen::Wait);
            }
            let (first, rest) = resolved.split_first()?;
            let at = if first == "crate" {
                here()?
            } else {
                crates.get(first)?.clone()
            };
            let path = std::iter::once("crate".to_string())
                .chain(rest.iter().cloned())
                .collect();
            Some(Seen::Function((at, path)))
        }
        Expr::MethodCall(call) => {
            let method = call.method.to_string();
            // A call does not name its receiver's type, so a waiting method counts in its own body instead.
            (RECEIVES.contains(&method.as_str()) && loops.hold(call.method.span().start())).then_some(Seen::Wait)
        }
        _ => None,
    }
}

fn own(cx: &Cx) -> Option<Key> {
    Some((folder(cx.krate()?), cx.function()?.to_vec()))
}

/// The stretches of the file that loops cover, from the keyword to the closing brace.
#[derive(Default)]
struct Loops(Vec<(LineColumn, LineColumn)>);

impl Loops {
    fn enter(&mut self, expr: &Expr) {
        let (start, body) = match expr {
            Expr::Loop(found) => (found.loop_token.span, &found.body),
            Expr::While(found) => (found.while_token.span, &found.body),
            Expr::ForLoop(found) => (found.for_token.span, &found.body),
            _ => return,
        };
        self.0.push((start.start(), body.brace_token.span.close().end()));
    }

    fn hold(&self, at: LineColumn) -> bool {
        self.0.iter().any(|(start, end)| *start <= at && at <= *end)
    }
}

/// The test functions with what their bodies wait for and call.
#[derive(Default)]
struct Bodies {
    crates: BTreeMap<String, String>,
    loops: Loops,
    /// The name of the function the next `function` hook enters if it is a test.
    test: Option<String>,
    tests: BTreeSet<Key>,
    waits: BTreeSet<Key>,
    calls: BTreeMap<Key, Vec<Seen>>,
    called: Vec<Seen>,
}

impl Bodies {
    /// The helpers: the functions that wait, then those that call one, until no more are found.
    fn settle(self) -> Helpers {
        let mut helpers = Helpers {
            crates: self.crates,
            functions: self.waits,
            called: BTreeSet::new(),
        };
        loop {
            let more: Vec<Key> = (self.calls.iter())
                .filter(|(key, _)| !helpers.functions.contains(*key))
                .filter(|(_, calls)| calls.iter().any(|call| helpers.waits(call)))
                .map(|(key, _)| key.clone())
                .collect();
            if more.is_empty() {
                break;
            }
            helpers.functions.extend(more);
        }
        let functions: BTreeSet<&Key> = (self.called.iter())
            .filter_map(|seen| match seen {
                Seen::Function(key) => Some(key),
                Seen::Wait => None,
            })
            .collect();
        helpers.called = (helpers.functions.iter())
            .filter(|key| functions.contains(key))
            .cloned()
            .collect();
        helpers
    }
}

impl Helpers {
    fn waits(&self, seen: &Seen) -> bool {
        match seen {
            Seen::Wait => true,
            Seen::Function(key) => self.functions.contains(key),
        }
    }
}

impl Hooks for Bodies {
    fn item(&mut self, _cx: &Cx, item: &Item) {
        if let Item::Fn(function) = item {
            let test = function.attrs.iter().any(|attr| {
                attr.path()
                    .segments
                    .last()
                    .is_some_and(|segment| segment.ident == "test")
            });
            self.test = test.then(|| function.sig.ident.to_string());
        }
    }

    fn function(&mut self, cx: &Cx, signature: &syn::Signature, _body: &syn::Block) {
        let test = self.test.take().is_some_and(|name| signature.ident == name);
        let Some(key) = own(cx) else { return };
        if test {
            self.tests.insert(key);
        }
    }

    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        self.loops.enter(expr);
        if cx.build() != Build::Test {
            return;
        }
        let Some(seen) = seen(cx, &self.crates, &self.loops, expr) else {
            return;
        };
        let helper = own(cx).filter(|key| !self.tests.contains(key));
        match (seen, helper) {
            (Seen::Wait, Some(key)) => {
                self.waits.insert(key);
            }
            (Seen::Wait, None) => {}
            (call, Some(key)) => {
                self.called.push(call.clone());
                self.calls.entry(key).or_default().push(call);
            }
            (call, None) => self.called.push(call),
        }
    }
}

/// The waits of the test code of one file outside the helpers' bodies.
struct Waits<'h> {
    helpers: &'h Helpers,
    loops: Loops,
    found: Vec<usize>,
}

impl Hooks for Waits<'_> {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        self.loops.enter(expr);
        if cx.build() != Build::Test {
            return;
        }
        let in_helper = own(cx).is_some_and(|key| {
            self.helpers.called.contains(&key) || key.1.last().is_some_and(|name| POLLS.contains(&name.as_str()))
        });
        if in_helper {
            return;
        }
        if seen(cx, &self.helpers.crates, &self.loops, expr).is_some_and(|seen| self.helpers.waits(&seen)) {
            self.found.push(line(expr.span()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    fn counted(files: &[(&str, &str)]) -> usize {
        let mut all = files.to_vec();
        all.push(("crates/x/src/lib.rs", ""));
        all.sort_by_key(|(path, _)| *path);
        all.dedup_by_key(|(path, _)| *path);
        count(&snippets(&all)).values().map(Vec::len).sum()
    }

    #[test]
    fn polls_and_sleeps_count_in_tests_however_they_are_named() {
        let code = "fn wait() { std::thread::sleep(d); }\n#[cfg(test)]\nmod tests {\n    use std::thread;\n    \
                    use std::thread::sleep;\n    use ide_core::testing::eventually;\n    #[test]\n    fn t() {\n        \
                    thread::sleep(d);\n        sleep(d);\n        eventually(d, \"x\", || true);\n        \
                    ide_core::testing::eventually_ok(d, || Ok::<_, String>(()));\n        clock.sleep(d);\n        \
                    tokio::time::sleep(d);\n    }\n    pub fn eventually(d: D) { std::thread::sleep(d); }\n}\n";
        assert_eq!(counted(&[("crates/x/src/lib.rs", code)]), 4);
    }

    #[test]
    fn a_helper_that_waits_counts_at_each_call_and_not_in_its_body() {
        let code = "#[cfg(test)]\nmod tests {\n    fn until(f: F) { while !f() { std::thread::sleep(d); } }\n    \
                    fn settled() { until(|| true); }\n    fn quiet() -> u8 { 1 }\n    #[test]\n    fn a() {\n        \
                    until(|| true);\n        until(|| true);\n        assert_eq!(quiet(), 1);\n    }\n    #[test]\n    \
                    fn b() { assert!({ settled(); true }); }\n}\n";
        assert_eq!(counted(&[("crates/x/src/lib.rs", code)]), 3);
    }

    #[test]
    fn a_receive_with_a_deadline_counts_in_a_loop_only() {
        let code = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {\n        rx.recv_timeout(d).unwrap();\n        \
                    loop {\n            if rx.recv_timeout(left).is_ok() { break; }\n        }\n        \
                    while let Ok(x) = rx.recv_timeout(d) {}\n        for _ in 0..3 { let _ = rx.recv_deadline(t); }\n    \
                    }\n}\n";
        assert_eq!(counted(&[("crates/x/src/lib.rs", code)]), 3);
    }

    #[test]
    fn a_helper_in_a_shared_test_module_counts_where_it_is_called_and_a_waiting_method_in_its_body() {
        let common = "pub fn ready() { loop { if rx.recv_timeout(d).is_ok() { return; } } }\npub struct Run;\n\
                      impl Run {\n    pub fn settle(&self) { crate::common::ready(); }\n    \
                      pub fn name(&self) -> u8 { 1 }\n}\n";
        let one =
            "mod common;\n#[test]\nfn one() { common::ready(); let run = common::Run; run.settle(); run.name(); }\n";
        let two = "mod common;\nuse common::ready;\n#[test]\nfn two() { ready(); ready(); }\n";
        let files = [
            ("crates/x/tests/common/mod.rs", common),
            ("crates/x/tests/one.rs", one),
            ("crates/x/tests/two.rs", two),
        ];
        assert_eq!(counted(&files), 4);
    }

    #[test]
    fn a_helper_of_another_crates_test_support_counts_where_it_is_called() {
        let support = "#[cfg(feature = \"testing\")]\npub mod testing {\n    \
                       pub fn settle() { std::thread::sleep(d); }\n}\n";
        let user = "#[cfg(test)]\nmod tests {\n    use ide_y::testing::settle;\n    #[test]\n    fn t() { settle(); \
                    ide_y::testing::settle(); }\n}\n";
        let files = [("crates/ide-y/src/lib.rs", support), ("crates/x/src/lib.rs", user)];
        assert_eq!(counted(&files), 2);
    }

    #[test]
    fn production_code_does_not_count() {
        let code = "fn until() { std::thread::sleep(d); }\nfn run() { until(); loop { rx.recv_timeout(d); } }\n";
        assert_eq!(counted(&[("crates/x/src/lib.rs", code)]), 0);
    }
}
