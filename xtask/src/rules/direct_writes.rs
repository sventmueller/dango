//! No direct write over a file in production code of `crates/` and `src/` (E527): a crash or a full disk between the
//! cut and the last byte leaves half a file, so what replaces a file goes through the safe writers of `ide-core` and
//! `ide-document`. Refused are `fs::write`, `File::create`, `fs::copy` and `OpenOptions` with `truncate(true)`, also as a
//! function handed on. A file nobody else reads until it is whole may be written directly: `ALLOWED` names those places
//! with the reason, and an entry nothing needs fails too.

use std::collections::BTreeSet;

use syn::Expr;

use crate::source::{Build, Cx, Hooks, Workspace, line, walk};

/// The safe writers themselves.
const WRITERS: [&str; 2] = [
    "crates/ide-core/src/atomic_write.rs",
    "crates/ide-document/src/disk/write.rs",
];

/// What in `std::fs` puts new content over a file.
const REPLACING: [&[&str]; 3] = [
    &["std", "fs", "write"],
    &["std", "fs", "copy"],
    &["std", "fs", "File", "create"],
];

/// A function that may write directly: its file, its path in there, and why.
type Allowed = (&'static str, &'static str, &'static str);

const ALLOWED: &[Allowed] = &[
    (
        "crates/ide-cloud/src/lib.rs",
        "copy_out",
        "a new name in the temporary folder for each copy",
    ),
    (
        "crates/ide-companion/src/outbox/file.rs",
        "write_atomic",
        "a safe writer of its own for the iPhone: flushed beside the file, then renamed",
    ),
    (
        "crates/ide-companion-ios/src/diag.rs",
        "append",
        "the diagnostic log, written beside the old one and renamed",
    ),
    (
        "crates/ide-companion-ios/src/remote_model.rs",
        "with_file",
        "a scratch file named by the command's id, shown only once it is whole",
    ),
    (
        "crates/ide-companion-ios/src/thread/attach.rs",
        "encode",
        "a new name for each picture, handed on only once it is whole",
    ),
    (
        "crates/ide-companion-ios/src/thread/attach.rs",
        "shrink",
        "a small copy for the history, named by its command and position",
    ),
    (
        "crates/ide-companion-ios/src/thread_model/pictures.rs",
        "save",
        "a new name for each picture in the temporary folder",
    ),
    (
        "crates/ide-dap/src/session/start.rs",
        "connect",
        "the recording of a debug session, a log that grows with it",
    ),
    ("crates/ide-factory/src/order_files.rs", "put", "a name nothing has yet"),
    (
        "crates/ide-git/src/as_text.rs",
        "compared_outside",
        "a private scratch folder for one comparison",
    ),
    (
        "crates/ide-git/src/checkpoint/disk.rs",
        "Disk::replace_index",
        "the copy beside git's index, renamed onto it",
    ),
    (
        "crates/ide-git/src/checkpoint/disk.rs",
        "Disk::temporary_index",
        "a private scratch folder",
    ),
    (
        "crates/ide-git/src/checkpoint/mod.rs",
        "create_store",
        "a new folder that gets its name once it is whole",
    ),
    (
        "crates/ide-git/src/gate_dir.rs",
        "GateGitDir::build",
        "a folder made anew for each gate",
    ),
    (
        "crates/ide-git/src/gate_dir.rs",
        "GateGitDir::neutral_environment",
        "a fixed text written before the gate that reads it starts",
    ),
    (
        "crates/ide-git/src/gate_dir.rs",
        "copy_file",
        "into the gate's new folder",
    ),
    (
        "crates/ide-git/src/gate_dir.rs",
        "copy_tree",
        "into the gate's new folder",
    ),
    (
        "crates/ide-health/src/unclean_exit.rs",
        "begin_with",
        "an empty mark whose name says everything",
    ),
    (
        "crates/ide-leitstand/src/desk.rs",
        "prepare",
        "a folder made anew before the builder that reads it starts",
    ),
    (
        "crates/ide-leitstand/src/freeze.rs",
        "copy",
        "into a folder made anew for each freeze, or to a path of a new worktree where nothing is yet",
    ),
    (
        "crates/ide-lsp/src/install/archive.rs",
        "gunzip",
        "a scratch file, moved to its place once it is whole",
    ),
    (
        "crates/ide-lsp/src/install/built.rs",
        "nuget",
        "a scratch folder made anew for each installation",
    ),
    (
        "crates/ide-lsp/src/install/node.rs",
        "npm",
        "into the installation's new folder, which gets its name once it is whole",
    ),
    (
        "crates/ide-lsp/src/installed.rs",
        "note_size",
        "into the installation's new folder, which gets its name once it is whole",
    ),
    (
        "crates/ide-lsp/src/toolchain.rs",
        "write_gemfile",
        "into the installation's new folder, which gets its name once it is whole",
    ),
    (
        "crates/ide-mirror/src/copy.rs",
        "Round::file",
        "a scratch file, renamed into the copy once it is whole",
    ),
    (
        "crates/ide-net/src/download.rs",
        "download",
        "the callers' scratch file, checked by its hash before it is used",
    ),
    (
        "crates/ide-remote/src/connection.rs",
        "Connection::follow_further",
        "an empty mark",
    ),
    (
        "crates/ide-remote/src/session.rs",
        "run",
        "a number asked for again until it is answered",
    ),
    (
        "crates/ide-server-agents/src/kept_prompts/disk.rs",
        "over",
        "the last resort where the disk takes no new file, whose cut-off result counts as damaged",
    ),
    (
        "crates/ide-session/src/accounts.rs",
        "keep_codex_key",
        "written beside the old one and renamed, from a key the keychain keeps",
    ),
    (
        "crates/ide-session/src/accounts.rs",
        "share",
        "written beside the old one and renamed, and made again from the user's own file",
    ),
    (
        "crates/ide-session/src/history.rs",
        "rebuild_remote",
        "a scratch file removed once it was read",
    ),
    (
        "crates/ide-terminal-fuzz/build.rs",
        "main",
        "the build script's own output folder",
    ),
    (
        "crates/ide-ui-tests/src/run.rs",
        "start",
        "the helpers and result files of one test run in its scratch folder",
    ),
    (
        "crates/ide-wire/src/endpoint.rs",
        "Endpoint::record",
        "written beside the old one and renamed",
    ),
    (
        "crates/ide-wire-net/src/tls.rs",
        "write_beside",
        "half of a safe writer of its own: flushed beside the file, then renamed",
    ),
];

/// The direct writes that `ALLOWED` does not name, and the entries there that nothing needs.
pub(super) fn problems(ws: &Workspace) -> Vec<String> {
    review(ws, ALLOWED)
}

fn review(ws: &Workspace, allowed: &[Allowed]) -> Vec<String> {
    let mut writes = Writes::default();
    for source in &ws.files {
        let relative = source.relative.as_str();
        if super::in_product(relative) && !WRITERS.contains(&relative) {
            walk(source, Some(&ws.index), &mut writes);
        }
    }
    let mut needed = BTreeSet::new();
    let mut problems = Vec::new();
    for write in &writes.found {
        match allowed.iter().find(|(file, function, _)| write.file == *file && write.function == *function) {
            Some(entry) => {
                needed.insert(entry);
            }
            None => problems.push(format!(
                "{}:{}: {} in {} writes over a file directly; replace it through ide_core::atomic_write or \
                 ide_document::disk, or name a file nobody else reads before it is whole in xtask/src/rules/direct_writes.rs \
                 with the reason (E527)",
                write.file,
                write.line,
                write.what,
                if write.function.is_empty() { "a static" } else { &write.function },
            )),
        }
    }
    problems.extend(allowed.iter().filter(|entry| !needed.contains(entry)).map(|(file, function, _)| {
        format!(
            "xtask/src/rules/direct_writes.rs: {function} of {file} is allowed to write directly but does not; remove the \
             entry"
        )
    }));
    problems
}

struct Write {
    file: String,
    function: String,
    line: usize,
    what: String,
}

#[derive(Default)]
struct Writes {
    found: Vec<Write>,
}

impl Writes {
    fn note(&mut self, cx: &Cx, line: usize, what: String) {
        self.found.push(Write {
            file: cx.source.relative.clone(),
            function: function(cx),
            line,
            what,
        });
    }
}

impl Hooks for Writes {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        if cx.build() != Build::Production || cx.krate().is_none() {
            return;
        }
        match expr {
            Expr::Path(path) => {
                let names = cx.resolve(&path.path);
                if REPLACING.iter().any(|replacing| names == *replacing) {
                    self.note(cx, line(path.path.segments[0].ident.span()), names.join("::"));
                }
            }
            Expr::MethodCall(call) if call.method == "truncate" => {
                let cuts = matches!(call.args.first(), Some(Expr::Lit(lit)) if matches!(&lit.lit, syn::Lit::Bool(on) if on.value));
                if cuts {
                    self.note(cx, line(call.method.span()), "OpenOptions::truncate(true)".to_string());
                }
            }
            _ => {}
        }
    }
}

/// The function the walk is in, by its path from its module, such as `Store::save`.
fn function(cx: &Cx) -> String {
    let below = cx.module().len() + 1;
    cx.function()
        .map(|path| path[below.min(path.len())..].join("::"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    const CODE: &str = "use std::fs::{self, File};\nstruct S;\nimpl S {\n    fn save(&self) { fs::write(p, b); }\n}\n\
                        fn make() { File::create(p); }\nfn cut() { File::options().write(true).truncate(true).open(p); }\n\
                        fn twin() { fs::copy(a, b); }\nfn each() { list.iter().map(File::create); }\n";

    fn found(code: &str, allowed: &[Allowed]) -> Vec<String> {
        review(
            &snippets(&[("crates/ide-x/src/lib.rs", "mod a;\n"), ("crates/ide-x/src/a.rs", code)]),
            allowed,
        )
    }

    #[test]
    fn every_way_to_write_over_a_file_is_refused() {
        let problems = found(CODE, &[]);
        assert_eq!(problems.len(), 5, "{problems:#?}");
        assert!(problems[0].starts_with("crates/ide-x/src/a.rs:4: std::fs::write in S::save writes"));
        assert!(problems[2].contains("a.rs:7: OpenOptions::truncate(true) in cut"));
    }

    #[test]
    fn a_new_file_an_appended_one_a_shorter_list_and_tests_pass() {
        let code = "fn f() {\n    std::fs::File::create_new(p);\n    File::options().append(true).open(p);\n    \
                    list.truncate(3);\n    options.truncate(false);\n    std::fs::read(p);\n    \
                    ide_core::atomic_write::write(p, b);\n}\nuse std::fs::File;\n#[cfg(test)]\nmod tests {\n    \
                    fn t() { std::fs::write(p, b); }\n}\n";
        assert!(found(code, &[]).is_empty());
        let ws = snippets(&[(WRITERS[0], CODE), ("xtask/src/main.rs", CODE)]);
        assert!(review(&ws, &[]).is_empty());
    }

    #[test]
    fn an_exception_covers_its_function_alone_and_fails_once_nothing_needs_it() {
        let file = "crates/ide-x/src/a.rs";
        let problems = found(CODE, &[(file, "S::save", "a scratch file"), (file, "gone", "a socket")]);
        assert_eq!(problems.len(), 5, "{problems:#?}");
        assert!(!problems.iter().any(|problem| problem.contains("S::save")));
        assert!(problems[4].contains("gone of crates/ide-x/src/a.rs is allowed"));
    }
}
