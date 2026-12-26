//! The ceiling on `lock_ignoring_poison` in production code (E336): such a lock hands out after a panic whatever the
//! panicking holder left, which is sound only for data every step leaves whole; data kept consistent across several
//! fields takes `lock_repairing` with a repair that restores it.

use syn::Expr;

use crate::source::{Build, Cx, Hooks, line};

const METHOD: &str = "lock_ignoring_poison";

/// The lines that call `lock_ignoring_poison` in the production code of a file a crate reaches.
#[derive(Default)]
pub(super) struct IgnoredPoison {
    pub(super) found: Vec<usize>,
}

impl Hooks for IgnoredPoison {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        if cx.build() != Build::Production || cx.krate().is_none() {
            return;
        }
        let called = match expr {
            Expr::MethodCall(call) => Some(&call.method),
            Expr::Call(call) => match &*call.func {
                Expr::Path(path) => path.path.segments.last().map(|last| &last.ident),
                _ => None,
            },
            _ => None,
        };
        self.found
            .extend(called.filter(|name| *name == METHOD).map(|name| line(name.span())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    #[test]
    fn calls_in_production_code_count_and_those_of_tests_and_the_self_test_do_not() {
        let text = "fn run() {\n    a.lock_ignoring_poison().push(1);\n    \
                    LockIgnoringPoison::lock_ignoring_poison(&b);\n    c.lock_repairing(\"c\", |_| {});\n    \
                    // d.lock_ignoring_poison();\n}\n#[cfg(feature = \"selftest\")]\nfn probe() { \
                    e.lock_ignoring_poison(); }\n#[cfg(test)]\nmod tests {\n    fn t() { \
                    f.lock_ignoring_poison(); }\n}\n";
        let ws = snippets(&[("crates/x/src/lib.rs", text)]);
        let mut hooks = IgnoredPoison::default();
        walk(ws.file("crates/x/src/lib.rs").unwrap(), Some(&ws.index), &mut hooks);
        assert_eq!(hooks.found, [2, 3]);
    }
}
