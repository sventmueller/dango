//! The ratchet on waits in test code (E354): `eventually`, `eventually_ok` and `thread::sleep` poll or pause for a
//! state another thread reaches some time, where a manual clock and a seeded run queue (`ide_core::testing`) reach it
//! in an order the test decides.

use syn::Expr;

use crate::source::{Build, Cx, Hooks};

/// The polls and pauses of the test code of a file.
#[derive(Default)]
pub(super) struct Waits {
    pub(super) found: usize,
}

impl Hooks for Waits {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        // The polls of `eventually` and `eventually_ok` themselves are the wait their callers count for.
        let in_poll = cx
            .function()
            .and_then(<[String]>::last)
            .is_some_and(|name| name == "eventually" || name == "eventually_ok");
        if cx.build() != Build::Test || in_poll {
            return;
        }
        let Expr::Call(call) = expr else { return };
        let Expr::Path(path) = &*call.func else { return };
        let resolved = cx.resolve(&path.path);
        let wait = match resolved.last().map(String::as_str) {
            Some("eventually" | "eventually_ok") => true,
            Some("sleep") => resolved.iter().any(|segment| segment == "thread"),
            _ => false,
        };
        if wait {
            self.found += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    fn count(code: &str) -> usize {
        let ws = snippets(&[("crates/x/src/lib.rs", code)]);
        let mut hooks = Waits::default();
        walk(ws.file("crates/x/src/lib.rs").unwrap(), Some(&ws.index), &mut hooks);
        hooks.found
    }

    #[test]
    fn polls_and_sleeps_count_in_tests_however_they_are_named() {
        let code = "fn wait() { std::thread::sleep(d); }\n#[cfg(test)]\nmod tests {\n    use std::thread;\n    \
                    use std::thread::sleep;\n    use ide_core::testing::eventually;\n    fn t() {\n        \
                    thread::sleep(d);\n        sleep(d);\n        eventually(d, \"x\", || true);\n        \
                    ide_core::testing::eventually_ok(d, || Ok::<_, String>(()));\n        clock.sleep(d);\n        \
                    tokio::time::sleep(d);\n    }\n    pub fn eventually(d: D) { std::thread::sleep(d); }\n}\n";
        assert_eq!(count(code), 4);
    }
}
