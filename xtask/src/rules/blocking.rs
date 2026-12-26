//! The ceiling (E197, E513) on what the app's AppKit code may wait for on the main thread: a call into `std::fs`, a
//! question to the disk about a path, such as whether it exists, which waits forever where a network volume hangs, and
//! a `.recv()` without a limit.
//!
//! What runs on a worker is left out as far as the syntax tells: a closure handed to a lane or a thread (`STARTERS`), up
//! to one handed back to the main thread (`RETURNERS`), and a function that calls `main_guard::blocking`, which reports
//! itself in debug builds when it runs on the main thread after all.

use proc_macro2::{LineColumn, Span};
use syn::spanned::Spanned;
use syn::{Expr, Stmt};

use crate::source::{Build, Cx, Hooks, line};

/// The methods of `Path` and `File` that wait on the disk.
const ASKS: [&str; 10] = [
    "exists",
    "try_exists",
    "is_dir",
    "is_file",
    "is_symlink",
    "metadata",
    "symlink_metadata",
    "canonicalize",
    "read_dir",
    "read_link",
];

/// The app's own functions that wait on the disk, by their last two names; the main thread asks `crate::trust` instead.
const APP_ASKS: [[&str; 2]; 3] = [
    ["project", "is_trusted"],
    ["project", "too_broad"],
    ["project", "trust"],
];

/// Those of `ASKS` that `Metadata` and `FileType` answer too, without the disk.
const OF_METADATA: [&str; 3] = ["is_dir", "is_file", "is_symlink"];

/// The names this code gives a `Metadata` or a `FileType`.
const METADATA_NAMES: [&str; 6] = ["meta", "metadata", "m", "kind", "file_type", "before"];

/// The functions and methods that run a closure they are handed on another thread.
const STARTERS: [&str; 10] = [
    "ask",
    "ask_within",
    "asked_within",
    "try_run",
    "spawn",
    "spawn_with",
    "spawn_joined",
    "detach",
    "detach_or_run",
    "detach_answering",
];

/// The functions that run a closure they are handed on the main thread.
const RETURNERS: [&str; 5] = [
    "main_soon",
    "main_after",
    "main_on_run_loop",
    "main_in_modal_too",
    "later_in_modal_too",
];

/// The functions that run their last closure on the main thread, with what the others found on another one.
const ANSWERERS: [&str; 2] = ["asked", "asked_here"];

/// The lines of a file's production code that may wait on the main thread.
#[derive(Default)]
pub(super) struct Blocking {
    pub(super) found: Vec<usize>,
    /// The closures and functions entered whose thread is known, and whether that is a worker.
    threads: Vec<(LineColumn, LineColumn, bool)>,
}

impl Blocking {
    fn mark(&mut self, span: Span, worker: bool) {
        self.threads.push((span.start(), span.end(), worker));
    }

    /// Whether the innermost stretch around `at` whose thread is known runs on a worker.
    fn on_worker(&self, at: LineColumn) -> bool {
        self.threads
            .iter()
            .filter(|(start, end, _)| *start <= at && at < *end)
            .max_by_key(|(start, ..)| *start)
            .is_some_and(|(.., worker)| *worker)
    }

    fn mark_closures<'a>(&mut self, called: &str, args: impl IntoIterator<Item = &'a Expr>) {
        let (starts, answers) = (STARTERS.contains(&called), ANSWERERS.contains(&called));
        if !starts && !answers && !RETURNERS.contains(&called) {
            return;
        }
        let mut args = args.into_iter().peekable();
        while let Some(arg) = args.next() {
            if let Expr::Closure(closure) = arg {
                self.mark(closure.span(), starts || answers && args.peek().is_some());
            }
        }
    }

    fn count(&mut self, cx: &Cx, span: Span) {
        if cx.build() == Build::Production && !self.on_worker(span.start()) {
            self.found.push(line(span));
        }
    }
}

impl Hooks for Blocking {
    fn function(&mut self, cx: &Cx, _signature: &syn::Signature, body: &syn::Block) {
        let guarded = body.stmts.iter().any(|stmt| {
            matches!(stmt, Stmt::Expr(Expr::Call(call), _)
                if matches!(&*call.func, Expr::Path(path)
                    if cx.resolve(&path.path).ends_with(&["main_guard".to_string(), "blocking".to_string()])))
        });
        self.mark(body.span(), guarded);
    }

    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        match expr {
            Expr::Call(call) => {
                if let Expr::Path(path) = &*call.func
                    && let Some(last) = path.path.segments.last()
                {
                    self.mark_closures(&last.ident.to_string(), &call.args);
                }
            }
            Expr::MethodCall(call) => {
                let name = call.method.to_string();
                self.mark_closures(&name, &call.args);
                let asks = ASKS.contains(&name.as_str())
                    && !(OF_METADATA.contains(&name.as_str()) && is_metadata(&call.receiver));
                if call.args.is_empty() && (asks || name == "recv") {
                    self.count(cx, call.method.span());
                }
            }
            Expr::Path(path) if waits(&cx.resolve(&path.path)) => self.count(cx, path.span()),
            _ => {}
        }
    }
}

/// Whether the function or type at the path `names` waits on the disk.
fn waits(names: &[String]) -> bool {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    match names.as_slice() {
        ["std", "fs", ..] => true,
        [.., "Path" | "PathBuf", name] => ASKS.contains(name),
        [.., owner, name] => APP_ASKS.contains(&[*owner, *name]),
        _ => false,
    }
}

/// Whether `receiver` is a `Metadata` or a `FileType` rather than a path, by its name or by the call that gave it.
fn is_metadata(receiver: &Expr) -> bool {
    match receiver {
        Expr::Path(path) => path
            .path
            .get_ident()
            .is_some_and(|name| METADATA_NAMES.iter().any(|known| name == known)),
        Expr::MethodCall(call) => ["metadata", "symlink_metadata", "file_type"]
            .iter()
            .any(|name| call.method == name),
        Expr::Try(tried) => is_metadata(&tried.expr),
        Expr::Reference(reference) => is_metadata(&reference.expr),
        Expr::Paren(paren) => is_metadata(&paren.expr),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    /// The lines of `code` that may wait on the main thread.
    fn lines(code: &str) -> Vec<usize> {
        let ws = snippets(&[("src/main.rs", "mod a;\n"), ("src/a.rs", code)]);
        let mut hooks = Blocking::default();
        walk(ws.file("src/a.rs").unwrap(), Some(&ws.index), &mut hooks);
        hooks.found
    }

    #[test]
    fn calls_into_std_fs_and_recv_count_however_they_are_named_and_tests_do_not() {
        let found = lines(
            "use std::fs::{self, File};\nuse std::fs::read as load;\nfn f() {\n    std::fs::write(p, b);\n    \
             fs::read(p);\n    File::open(p);\n    load(p);\n    rx.recv();\n    rx.recv_timeout(d);\n    \
             other::fs::read(p);\n}\n#[cfg(test)]\nmod tests {\n    fn t() { std::fs::read(p); rx.recv(); }\n}\n",
        );
        assert_eq!(found, [4, 5, 6, 7, 8]);
    }

    #[test]
    fn methods_and_paths_of_a_path_count_and_those_of_its_metadata_do_not() {
        let found = lines(
            "use std::path::Path;\nfn f(p: &Path) {\n    p.exists();\n    a.iter().filter(|p| p.is_dir());\n    \
             q.filter(Path::is_file);\n    p.metadata()?.is_file();\n    x.is_some_and(|meta| meta.is_dir());\n    \
             graph.metadata(node);\n    format!(\"{}\", p.canonicalize());\n}\n",
        );
        assert_eq!(found, [3, 4, 5, 6, 9]);
    }

    #[test]
    fn what_a_lane_or_a_thread_runs_is_left_out_until_it_comes_back() {
        let found = lines(
            "fn f() {\n    DISK.ask(move || std::fs::read(p), move |there| {\n        q.is_dir();\n        \
             main_soon(move || {\n            r.is_dir();\n        });\n    });\n    spawn(\"x\", || p.is_file());\n    \
             p.is_file();\n}\n",
        );
        assert_eq!(found, [5, 9]);
    }

    #[test]
    fn what_hears_the_answer_of_a_lane_runs_on_the_main_thread() {
        let found = lines(
            "fn f() {\n    disk::asked(&READS, \"x\", move || p.exists(), |there| {\n        q.exists();\n    });\n    \
             disk::asked_within(&READS, move || p.is_dir());\n}\n",
        );
        assert_eq!(found, [3]);
    }

    #[test]
    fn the_apps_own_questions_about_trust_count_too() {
        let found = lines(
            "fn f() {\n    crate::project::is_trusted(&root);\n    crate::trust::is_trusted(cx, &root);\n    \
             LANE.try_run(move || crate::project::trust(&root));\n}\n",
        );
        assert_eq!(found, [2]);
    }

    #[test]
    fn a_function_that_says_it_blocks_is_a_workers_and_one_around_it_is_not() {
        let found = lines(
            "fn f() {\n    ide_core::main_guard::blocking(\"looking\");\n    p.exists();\n}\nfn g() {\n    \
             std::fs::read(p);\n}\n",
        );
        assert_eq!(found, [6]);
    }
}
