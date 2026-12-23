//! Helpers several crates need live once, in `ide-core`, and the others call or re-export them: shell quoting, the wall
//! clock in milliseconds, whether a file is a program; and in `ide-git-files` the reading of git's `.git` files. A free function of such a
//! name elsewhere is a new copy, whose differences from the original are how the copies drifted apart before. xtask
//! keeps its own, since it depends on no crate of the app.

use syn::Item;

use crate::source::{Cx, Hooks, line};

/// Each helper's name and the file that holds it.
const HOMES: [(&str, &str); 8] = [
    ("quote", "crates/ide-core/src/shell_quote.rs"),
    ("quote_any_shell", "crates/ide-core/src/shell_quote.rs"),
    ("now_ms", "crates/ide-core/src/clock.rs"),
    ("now_ms_f64", "crates/ide-core/src/clock.rs"),
    ("is_executable", "crates/ide-core/src/program.rs"),
    ("gitdir_of", "crates/ide-git-files/src/lib.rs"),
    ("git_path", "crates/ide-git-files/src/lib.rs"),
    ("packed_refs", "crates/ide-git-files/src/lib.rs"),
];

/// The functions of a helper's name that may stay outside its home, by file and name.
const KEPT: [(&str, &str); 2] = [
    // ide-cloud builds for the iPhone app, which ide-core does not.
    ("crates/ide-cloud/src/seal.rs", "now_ms"),
    // It counts the call into the file system before it hands the question to ide-core.
    ("crates/ide-suggest/src/disk.rs", "is_executable"),
];

/// The free functions that copy a helper `HOMES` names.
#[derive(Default)]
pub(super) struct Copies {
    pub(super) problems: Vec<String>,
}

impl Hooks for Copies {
    fn item(&mut self, cx: &Cx, item: &Item) {
        let Item::Fn(function) = item else { return };
        let relative = cx.source.relative.as_str();
        let found = function.sig.ident.to_string();
        let Some((_, home)) = HOMES.iter().find(|(helper, _)| *helper == found) else {
            return;
        };
        if relative == *home || relative.starts_with("xtask/") || KEPT.contains(&(relative, found.as_str())) {
            return;
        }
        self.problems.push(format!(
            "{relative}:{}: fn {found} copies the helper in {home}; call it or re-export it with `use` instead",
            line(function.sig.ident.span())
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    fn problems(file: &str, code: &str) -> Vec<String> {
        let ws = snippets(&[(file, code)]);
        let mut hooks = Copies::default();
        walk(ws.file(file).unwrap(), Some(&ws.index), &mut hooks);
        hooks.problems
    }

    #[test]
    fn a_copy_of_a_helper_fails_at_top_level_and_inside_a_function() {
        let code = "fn quote(text: &str) -> String {\n    todo()\n}\nfn f() {\n    fn now_ms() -> u64 { 0 }\n}\n";
        let found = problems("crates/ide-x/src/lib.rs", code);
        assert_eq!(found.len(), 2, "{found:#?}");
        assert!(found[0].starts_with(
            "crates/ide-x/src/lib.rs:1: fn quote copies the helper in crates/ide-core/src/shell_quote.rs"
        ));
        assert!(
            found[1]
                .starts_with("crates/ide-x/src/lib.rs:5: fn now_ms copies the helper in crates/ide-core/src/clock.rs")
        );
    }

    #[test]
    fn the_home_a_re_export_a_method_another_name_xtask_and_the_kept_copies_pass() {
        let home = "pub fn is_executable(path: &Path) -> bool { todo() }\n";
        assert!(problems("crates/ide-core/src/program.rs", home).is_empty());
        let reexport = "pub use ide_core::program::is_executable;\npub(crate) use ide_core::shell_quote::quote;\n";
        assert!(problems("crates/ide-process/src/tool.rs", reexport).is_empty());
        let method = "struct S;\nimpl S {\n    fn quote(&self) -> String { todo() }\n}\nfn quoted() {}\n";
        assert!(problems("crates/ide-x/src/lib.rs", method).is_empty());
        assert!(problems("xtask/src/probe.rs", "fn is_executable(p: &Path) -> bool { todo() }\n").is_empty());
        assert!(problems("crates/ide-cloud/src/seal.rs", "fn now_ms() -> u64 { 0 }\n").is_empty());
        assert!(!problems("crates/ide-cloud/src/other.rs", "fn now_ms() -> u64 { 0 }\n").is_empty());
    }
}
