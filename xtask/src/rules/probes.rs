//! Self-test hooks of a production file live in its child module `selftest_probe` (`foo.rs` → `foo/selftest_probe.rs`,
//! CLAUDE.md), so a module named `selftest` stands only inside one, where it keeps the name callers such as Tapa's
//! self-test use. Exempt are the self-test's harness, the app's `src/selftest`, and xtask's runner, which are no
//! hooks of a production file; so are a crate's test-support modules with names of their own, such as
//! `ide-session`'s `stand_in`, which stand in for a part rather than reach into one.

use syn::Item;

use crate::source::{Cx, Hooks, line};

/// The module that holds a production file's self-test hooks.
const PROBE: &str = "selftest_probe";

/// The name a self-test module outside `PROBE` would have.
const SELFTEST: &str = "selftest";

/// The `mod selftest` declarations outside a `selftest_probe` module.
#[derive(Default)]
pub(super) struct Probes {
    pub(super) problems: Vec<String>,
}

impl Hooks for Probes {
    fn item(&mut self, cx: &Cx, item: &Item) {
        let Item::Mod(module) = item else { return };
        let relative = cx.source.relative.as_str();
        if module.ident != SELFTEST || exempt(relative) || cx.module().iter().any(|m| m == PROBE) {
            return;
        }
        self.problems.push(format!(
            "{relative}:{}: a self-test module outside {PROBE}; move it into the file's {PROBE} child module and \
             re-export that with a glob (CLAUDE.md)",
            line(module.ident.span())
        ));
    }
}

/// Whether the file at `relative` belongs to the self-test's harness or xtask's runner.
fn exempt(relative: &str) -> bool {
    relative == "src/main.rs"
        || relative == "src/selftest.rs"
        || relative.starts_with("src/selftest/")
        || relative.starts_with("xtask/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    fn problems(files: &[(&str, &str)], file: &str) -> Vec<String> {
        let ws = snippets(files);
        let mut hooks = Probes::default();
        walk(ws.file(file).unwrap(), Some(&ws.index), &mut hooks);
        hooks.problems
    }

    #[test]
    fn a_selftest_module_beside_production_code_fails_inline_or_as_a_file() {
        let code = "#[cfg(feature = \"selftest\")]\npub mod selftest;\nmod b {\n    pub(crate) mod selftest {}\n}\n";
        let found = problems(&[("crates/ide-ui-x/src/lib.rs", code)], "crates/ide-ui-x/src/lib.rs");
        assert_eq!(found.len(), 2, "{found:#?}");
        assert!(found[0].starts_with("crates/ide-ui-x/src/lib.rs:2: a self-test module"));
        assert!(found[1].starts_with("crates/ide-ui-x/src/lib.rs:4: a self-test module"));
    }

    #[test]
    fn inside_selftest_probe_a_selftest_module_keeps_its_name() {
        let found = problems(
            &[
                (
                    "crates/ide-ui-x/src/lib.rs",
                    "#[cfg(feature = \"selftest\")]\nmod selftest_probe;\n#[cfg(feature = \"selftest\")]\npub use \
                     selftest_probe::*;\n",
                ),
                (
                    "crates/ide-ui-x/src/selftest_probe.rs",
                    "pub mod selftest;\nmod inner {\n    mod selftest {}\n}\n",
                ),
            ],
            "crates/ide-ui-x/src/selftest_probe.rs",
        );
        assert!(found.is_empty(), "{found:#?}");
    }

    #[test]
    fn the_harness_the_runner_and_test_support_of_their_own_name_pass() {
        assert!(problems(&[("src/main.rs", "mod selftest;\n")], "src/main.rs").is_empty());
        assert!(problems(&[("xtask/src/main.rs", "mod selftest;\n")], "xtask/src/main.rs").is_empty());
        let support = "#[cfg(feature = \"selftest\")]\npub mod stand_in;\n#[cfg(feature = \"selftest\")]\nmod probe;\n";
        assert!(problems(&[("crates/ide-x/src/lib.rs", support)], "crates/ide-x/src/lib.rs").is_empty());
    }
}
