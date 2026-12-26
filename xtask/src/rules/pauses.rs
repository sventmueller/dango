//! The ceiling on the self-test's fixed pauses: calls of `helpers::after` and of `sleep`, which wait a set time where a
//! wait for a state (`wait_until`, `wait_for`, `wait_on`, `wait_drawn`, `next_turn`) neither waits too long on a fast
//! Mac nor too short on a loaded one; `stays`, which checks that something does not happen over a bounded time, is no
//! pause either.

use syn::Expr;
use syn::spanned::Spanned as _;

use crate::source::{Build, Cx, Hooks, line};

use super::SELFTEST;

/// The polling of the condition waits themselves, which is no fixed pause of a scenario.
const POLL: [&str; 4] = ["crate", "selftest", "helpers", "poll"];

/// The lines of the fixed pauses in a file of the self-test.
#[derive(Default)]
pub(super) struct Pauses {
    pub(super) found: Vec<usize>,
}

/// Whether the file at `relative` is the self-test's.
pub(super) fn in_selftest(relative: &str) -> bool {
    relative.starts_with(&format!("{SELFTEST}/")) || relative == format!("{SELFTEST}.rs")
}

impl Hooks for Pauses {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        if cx.build() == Build::Test || cx.function().is_some_and(|f| f == POLL) {
            return;
        }
        let Expr::Call(call) = expr else { return };
        let Expr::Path(path) = &*call.func else { return };
        let resolved = cx.resolve(&path.path);
        let pause = match resolved.last().map(String::as_str) {
            Some("sleep") => true,
            Some("after") => resolved.iter().any(|segment| segment == "helpers"),
            _ => false,
        };
        if pause {
            self.found.push(line(call.span()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    const HELPERS: &str = "pub(crate) fn after(d: u64, f: impl FnOnce()) {}\nfn poll() { after(50, || {}); }\n";

    /// The pauses the walk finds in `file` of a self-test whose scenario is `scenario`.
    fn count(file: &str, scenario: &str) -> usize {
        let ws = snippets(&[
            ("src/main.rs", "#[cfg(feature = \"selftest\")]\nmod selftest;\n"),
            ("src/selftest.rs", "mod helpers;\nmod scenario;\n"),
            ("src/selftest/helpers.rs", HELPERS),
            ("src/selftest/scenario.rs", scenario),
        ]);
        let mut hooks = Pauses::default();
        walk(ws.file(file).unwrap(), Some(&ws.index), &mut hooks);
        hooks.found.len()
    }

    #[test]
    fn afters_and_sleeps_count_however_they_are_named_and_condition_waits_do_not() {
        let text = "use super::helpers::after;\nuse super::helpers as h;\nfn run() {\n    after(1, || {});\n    \
                    h::after(2, || {});\n    std::thread::sleep(d);\n    wait_until(|| true, |_| {});\n    \
                    other::after(3);\n    window.after(4);\n    // after(5, || {});\n}\n#[cfg(test)]\nmod tests \
                    {\n    fn t() { std::thread::sleep(d); }\n}\n";
        assert_eq!(count("src/selftest/scenario.rs", text), 3);
    }

    #[test]
    fn the_condition_helpers_are_no_pauses() {
        let text = "use super::helpers;\nfn run() {\n    helpers::wait_drawn(&window, || {});\n    \
                    helpers::next_turn(|| {});\n    helpers::stays(limit, || true, |_| {});\n    \
                    helpers::wait_windows_drawn(|| {});\n}\n";
        assert_eq!(count("src/selftest/scenario.rs", text), 0);
    }

    #[test]
    fn the_polling_of_the_condition_waits_is_no_pause() {
        assert_eq!(count("src/selftest/helpers.rs", "fn run() {}\n"), 0);
    }

    #[test]
    fn only_the_selftest_s_files_are_its() {
        assert!(in_selftest("src/selftest.rs") && in_selftest("src/selftest/tabs.rs"));
        assert!(!in_selftest("src/selftest_probe.rs") && !in_selftest("src/editor/selftest_probe.rs"));
    }
}
