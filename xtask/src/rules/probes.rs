//! Self-test hooks of a production file live in its child module `selftest_probe` (`foo.rs` → `foo/selftest_probe.rs`,
//! CLAUDE.md), so a module named `selftest` stands only inside one, where it keeps the name callers such as Tapa's
//! self-test use. Exempt are the self-test's harness, the app's `src/selftest`, and xtask's runner, which are no
//! hooks of a production file; so are a crate's test-support modules with names of their own, such as
//! `ide-session`'s `stand_in`, which stand in for a part rather than reach into one. The app's scenarios reach its
//! own probes only through `crate::probe`, never a `selftest_probe` module itself.

use syn::Item;

use crate::source::{Cx, Hooks, line};

/// The module that holds a production file's self-test hooks.
const PROBE: &str = "selftest_probe";

/// The name a self-test module outside `PROBE` would have.
const SELFTEST: &str = "selftest";

/// The `mod selftest` declarations outside a `selftest_probe` module, and the app's scenarios that name one of the
/// app's `selftest_probe` modules past `crate::probe`.
#[derive(Default)]
pub(super) struct Probes {
    pub(super) problems: Vec<String>,
}

impl Hooks for Probes {
    fn item(&mut self, cx: &Cx, item: &Item) {
        if let Item::Use(declaration) = item
            && scenario(&cx.source.relative)
            && let syn::UseTree::Path(first) = &declaration.tree
            && first.ident == "crate"
            && names_probe(&first.tree)
        {
            self.past_the_surface(cx, line(first.ident.span()));
        }
        let Item::Mod(module) = item else { return };
        let relative = cx.source.relative.as_str();
        if module.ident != SELFTEST || exempt(relative) || cx.module().iter().any(|m| m == PROBE) {
            return;
        }
        self.problems.push(format!(
            "{relative}:{}: a self-test module outside {PROBE}; move it into the file's {PROBE} child module \
             (CLAUDE.md)",
            line(module.ident.span())
        ));
    }

    fn path(&mut self, cx: &Cx, path: &syn::Path) {
        let mut segments = path.segments.iter();
        if scenario(&cx.source.relative)
            && segments.next().is_some_and(|first| first.ident == "crate")
            && let Some(probe) = segments.find(|segment| segment.ident == PROBE)
        {
            self.past_the_surface(cx, line(probe.ident.span()));
        }
    }
}

impl Probes {
    fn past_the_surface(&mut self, cx: &Cx, at: usize) {
        self.problems.push(format!(
            "{}:{at}: a scenario names a {PROBE} module of the app; ask crate::probe, the one surface of the app's own \
             probes, and add what it lacks there",
            cx.source.relative
        ));
    }
}

/// Whether the use tree below `crate` names a `selftest_probe` module anywhere.
fn names_probe(tree: &syn::UseTree) -> bool {
    match tree {
        syn::UseTree::Path(path) => path.ident == PROBE || names_probe(&path.tree),
        syn::UseTree::Name(name) => name.ident == PROBE,
        syn::UseTree::Rename(rename) => rename.ident == PROBE,
        syn::UseTree::Group(group) => group.items.iter().any(names_probe),
        syn::UseTree::Glob(_) => false,
    }
}

/// Whether the file at `relative` holds the app's self-test scenarios.
fn scenario(relative: &str) -> bool {
    relative == "src/selftest.rs" || relative.starts_with("src/selftest/")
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
    fn a_scenario_reaches_the_apps_probes_only_through_crate_probe() {
        let code = "use crate::window::selftest_probe::tab_count;\nuse crate::window::{Panel, selftest_probe};\n\
                    use crate::probe::{self, tab_titles};\nfn f() {\n    \
                    crate::terminal::selftest_probe::heard();\n    crate::probe::tab_count(c);\n    \
                    ide_ui_x::selftest_probe::seen();\n}\n";
        let found = problems(&[("src/selftest/tabs.rs", code)], "src/selftest/tabs.rs");
        assert_eq!(found.len(), 3, "{found:#?}");
        assert!(found[0].starts_with("src/selftest/tabs.rs:1: a scenario names"));
        assert!(found[1].starts_with("src/selftest/tabs.rs:2: a scenario names"));
        assert!(found[2].starts_with("src/selftest/tabs.rs:5: a scenario names"));
        assert!(problems(&[("src/window/mod.rs", code)], "src/window/mod.rs").is_empty());
    }

    #[test]
    fn the_harness_the_runner_and_test_support_of_their_own_name_pass() {
        assert!(problems(&[("src/main.rs", "mod selftest;\n")], "src/main.rs").is_empty());
        assert!(problems(&[("xtask/src/main.rs", "mod selftest;\n")], "xtask/src/main.rs").is_empty());
        let support = "#[cfg(feature = \"selftest\")]\npub mod stand_in;\n#[cfg(feature = \"selftest\")]\nmod probe;\n";
        assert!(problems(&[("crates/ide-x/src/lib.rs", support)], "crates/ide-x/src/lib.rs").is_empty());
    }
}
