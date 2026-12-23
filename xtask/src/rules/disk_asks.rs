//! The ratchet (E197, E513) on what the app's AppKit code asks the disk on the main thread: whether a path exists, what
//! it is and where it leads, each of which waits as long as the volume does, forever where a network one hangs.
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
const STARTERS: [&str; 8] = [
    "ask",
    "ask_within",
    "asked_within",
    "try_run",
    "spawn",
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

/// The calls of a file's production code that ask the disk on the main thread, each with its line.
#[derive(Default)]
pub(super) struct DiskAsks {
    pub(super) found: Vec<String>,
    /// The closures and functions entered whose thread is known, and whether that is a worker.
    threads: Vec<(LineColumn, LineColumn, bool)>,
}

impl DiskAsks {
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

    fn count(&mut self, cx: &Cx, span: Span, name: &str) {
        if !self.on_worker(span.start()) {
            self.found
                .push(format!("{}:{}: {name}", cx.source.relative, line(span)));
        }
    }
}

impl Hooks for DiskAsks {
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
                    let names = cx.resolve(&path.path);
                    if cx.build() == Build::Production
                        && APP_ASKS.iter().any(|asks| names.ends_with(&asks.map(str::to_string)))
                    {
                        self.count(cx, path.span(), &names.join("::"));
                    }
                }
            }
            Expr::MethodCall(call) => {
                let name = call.method.to_string();
                self.mark_closures(&name, &call.args);
                let asks = call.args.is_empty()
                    && ASKS.contains(&name.as_str())
                    && !(OF_METADATA.contains(&name.as_str()) && is_metadata(&call.receiver));
                if asks && cx.build() == Build::Production {
                    self.count(cx, call.method.span(), &name);
                }
            }
            Expr::Path(path) if cx.build() == Build::Production => {
                if let [.., owner, name] = cx.resolve(&path.path).as_slice()
                    && ["Path", "PathBuf"].contains(&owner.as_str())
                    && ASKS.contains(&name.as_str())
                {
                    self.count(cx, path.span(), name);
                }
            }
            _ => {}
        }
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

    /// The lines of `code` that ask the disk on the main thread.
    fn lines(code: &str) -> Vec<String> {
        let ws = snippets(&[("src/main.rs", "mod a;\n"), ("src/a.rs", code)]);
        let mut hooks = DiskAsks::default();
        walk(ws.file("src/a.rs").unwrap(), Some(&ws.index), &mut hooks);
        hooks.found
    }

    #[test]
    fn methods_and_paths_of_a_path_count_and_those_of_its_metadata_do_not() {
        let found = lines(
            "use std::path::Path;\nfn f(p: &Path) {\n    p.exists();\n    a.iter().filter(|p| p.is_dir());\n    \
             q.filter(Path::is_file);\n    p.metadata()?.is_file();\n    x.is_some_and(|meta| meta.is_dir());\n    \
             graph.metadata(node);\n    format!(\"{}\", p.canonicalize());\n}\n#[cfg(test)]\nmod tests {\n    fn t() { \
             p.exists(); }\n}\n",
        );
        assert_eq!(
            found,
            [
                "src/a.rs:3: exists",
                "src/a.rs:4: is_dir",
                "src/a.rs:5: is_file",
                "src/a.rs:6: metadata",
                "src/a.rs:9: canonicalize",
            ]
        );
    }

    #[test]
    fn what_a_lane_or_a_thread_runs_is_left_out_until_it_comes_back() {
        let found = lines(
            "fn f() {\n    DISK.ask(move || p.exists(), move |there| {\n        q.is_dir();\n        main_soon(move \
             || {\n            r.is_dir();\n        });\n    });\n    spawn(\"x\", || p.is_file());\n    \
             p.is_file();\n}\n",
        );
        assert_eq!(found, ["src/a.rs:5: is_dir", "src/a.rs:9: is_file"]);
    }

    #[test]
    fn what_hears_the_answer_of_a_lane_runs_on_the_main_thread() {
        let found = lines(
            "fn f() {\n    disk::asked(&READS, \"x\", move || p.exists(), |there| {\n        q.exists();\n    });\n    \
             disk::asked_within(&READS, move || p.is_dir());\n}\n",
        );
        assert_eq!(found, ["src/a.rs:3: exists"]);
    }

    #[test]
    fn the_apps_own_questions_about_trust_count_too() {
        let found = lines(
            "fn f() {\n    crate::project::is_trusted(&root);\n    crate::trust::is_trusted(cx, &root);\n    \
             LANE.try_run(move || crate::project::trust(&root));\n}\n",
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("src/a.rs:2: ") && found[0].ends_with("project::is_trusted"));
    }

    #[test]
    fn a_function_that_says_it_blocks_is_a_workers_and_one_around_it_is_not() {
        let found = lines(
            "fn f() {\n    ide_core::main_guard::blocking(\"looking\");\n    p.exists();\n}\nfn g() {\n    \
             p.exists();\n}\n",
        );
        assert_eq!(found, ["src/a.rs:6: exists"]);
    }
}
