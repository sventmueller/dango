//! Only `ide-mirror` writes into a remote workspace's copy (E207, E210): nothing else marks a file with the mode it
//! has there, and the code that holds the copy's folder, the remote workspace's crate and the app's half of it,
//! writes no file at all. Which path a write reaches is not known before it runs, so the rule covers what names the
//! copy; the copy's folders being read-only between rounds covers the rest.

use syn::Expr;

use crate::source::{Build, Cx, Hooks, line};

/// The crate that writes the copy.
const MIRROR: &str = "crates/ide-mirror/";

/// The function that marks a file of the copy with its mode there.
const MARK: [&str; 3] = ["ide_mirror", "copy_mark", "set"];

/// The code that holds a remote workspace's copy and its folder: the crate of the remote workspaces and the app's half
/// of them.
const HOLDERS: [&str; 2] = ["crates/ide-ui-remote/", "src/remote.rs"];

/// What in `std::fs` writes, removes or changes a file or folder.
const WRITING: [&str; 13] = [
    "write",
    "create_dir",
    "create_dir_all",
    "remove_file",
    "remove_dir",
    "remove_dir_all",
    "rename",
    "copy",
    "hard_link",
    "set_permissions",
    "File",
    "OpenOptions",
    "DirBuilder",
];

/// The writes into a remote workspace's copy that bypass `ide-mirror`.
#[derive(Default)]
pub(super) struct CopyWrites {
    pub(super) problems: Vec<String>,
}

impl Hooks for CopyWrites {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        let relative = cx.source.relative.as_str();
        if cx.build() != Build::Production || relative.starts_with(MIRROR) {
            return;
        }
        let Expr::Path(path) = expr else { return };
        let resolved = cx.resolve(&path.path);
        let names: Vec<&str> = resolved.iter().map(String::as_str).collect();
        let why = if names == MARK {
            "marks a file with a mode from the server, which only ide-mirror does"
        } else if HOLDERS.iter().any(|holder| relative.starts_with(holder)) && writes(&names) {
            "writes a file beside a remote workspace's copy, which only ide-mirror writes"
        } else {
            return;
        };
        self.problems.push(format!(
            "{relative}:{}: {} {why}; go through ide_mirror (CLAUDE.md, E207)",
            line(path.path.segments[0].ident.span()),
            names.join("::"),
        ));
    }
}

/// Whether the path `names` is something of `std::fs` or `ide_core::atomic_write` that writes.
fn writes(names: &[&str]) -> bool {
    match names {
        ["std", "fs", what, ..] => WRITING.contains(what),
        ["ide_core", "atomic_write", ..] => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    fn problems(files: &[(&str, &str)], file: &str) -> Vec<String> {
        let ws = snippets(files);
        let mut hooks = CopyWrites::default();
        walk(ws.file(file).unwrap(), Some(&ws.index), &mut hooks);
        hooks.problems
    }

    #[test]
    fn the_remote_workspaces_code_writes_no_file_however_it_names_the_call() {
        let code = "use std::fs::{self, File};\nfn f() {\n    fs::write(p, b);\n    File::create(p);\n    \
                    std::fs::read(p);\n    ide_core::atomic_write::write(p, b);\n}\n#[cfg(test)]\nmod tests {\n    \
                    fn t() { std::fs::write(p, b); }\n}\n";
        let found = problems(
            &[
                ("crates/ide-ui-remote/src/lib.rs", "mod a;\n"),
                ("crates/ide-ui-remote/src/a.rs", code),
            ],
            "crates/ide-ui-remote/src/a.rs",
        );
        assert_eq!(found.len(), 3, "{found:#?}");
        assert!(found[0].starts_with("crates/ide-ui-remote/src/a.rs:3: std::fs::write"));
        let elsewhere = problems(
            &[
                ("crates/ide-ui-x/src/lib.rs", "mod a;\n"),
                ("crates/ide-ui-x/src/a.rs", code),
            ],
            "crates/ide-ui-x/src/a.rs",
        );
        assert!(elsewhere.is_empty(), "{elsewhere:#?}");
    }

    #[test]
    fn only_ide_mirror_marks_a_file_with_its_mode_there() {
        let code = "use ide_mirror::copy_mark;\nfn f() {\n    copy_mark::set(p, 0o644);\n    copy_mark::mode(p);\n}\n";
        let outside = problems(
            &[("crates/ide-x/src/lib.rs", "mod a;\n"), ("crates/ide-x/src/a.rs", code)],
            "crates/ide-x/src/a.rs",
        );
        assert_eq!(outside.len(), 1, "{outside:#?}");
        assert!(outside[0].contains("ide_mirror::copy_mark::set"));
        let inside = problems(
            &[
                ("crates/ide-mirror/src/lib.rs", "mod a;\n"),
                ("crates/ide-mirror/src/a.rs", code),
            ],
            "crates/ide-mirror/src/a.rs",
        );
        assert!(inside.is_empty());
    }
}
