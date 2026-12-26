//! No exception from the panic lints (`unwrap_used`, `expect_used`, `panic`, `unreachable`) that covers a whole body in
//! production code: an `expect` on a function, `impl`, module or file lets every later `unwrap` there
//! through unseen as long as one is left, where one on the statement covers that statement alone; a function of one
//! statement is that statement. Test code and test support (features `testing`, `fuzzing`) are free, as `.clippy.toml`
//! leaves tests.

use syn::punctuated::Punctuated;
use syn::{Attribute, Meta, Token};

use crate::source::{Build, Cx, Hooks, line};

const LINTS: [&str; 4] = ["unwrap_used", "expect_used", "panic", "unreachable"];

/// The exceptions from the panic lints on whole bodies in the production code of a file a crate reaches.
#[derive(Default)]
pub(super) struct Exceptions {
    pub(super) problems: Vec<String>,
}

impl Hooks for Exceptions {
    fn attributes(&mut self, cx: &Cx, attrs: &[Attribute], whole: bool) {
        if !whole || cx.build() != Build::Production || cx.krate().is_none() {
            return;
        }
        for attr in attrs.iter().filter(|attr| excepts_panics(attr)) {
            self.problems.push(format!(
                "{}:{}: an exception from the panic lints on a whole body; put the expect on the statement that unwraps \
                 or panics, so it covers that statement alone",
                cx.source.relative,
                line(attr.pound_token.span)
            ));
        }
    }
}

/// Whether `attr` is an `expect` or `allow` of one of `LINTS`.
fn excepts_panics(attr: &Attribute) -> bool {
    if !(attr.path().is_ident("expect") || attr.path().is_ident("allow")) {
        return false;
    }
    let Ok(metas) = attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) else {
        return false;
    };
    metas.iter().any(|meta| {
        let segments: Vec<String> = meta.path().segments.iter().map(|s| s.ident.to_string()).collect();
        matches!(segments.as_slice(), [tool, lint] if tool == "clippy" && LINTS.contains(&lint.as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    fn lines(code: &str) -> Vec<String> {
        let ws = snippets(&[("crates/x/src/lib.rs", code)]);
        let mut hooks = Exceptions::default();
        walk(ws.file("crates/x/src/lib.rs").unwrap(), Some(&ws.index), &mut hooks);
        let place = |problem: &String| problem.split(':').nth(1).unwrap().to_string();
        hooks.problems.iter().map(place).collect()
    }

    #[test]
    fn exceptions_on_bodies_count_and_those_on_statements_and_in_tests_do_not() {
        let code = "#![expect(clippy::panic, reason = \"r\")]\n\
                    #[expect(clippy::unwrap_used, reason = \"r\")]\nfn a() { x.unwrap(); y.unwrap(); }\n\
                    #[expect(clippy::unwrap_used, reason = \"r\")]\nfn one() { x.unwrap() }\n\
                    #[allow(clippy::expect_used)]\nimpl S {\n    \
                    #[expect(clippy::unreachable, clippy::too_many_lines, reason = \"r\")]\n    fn b() { f(); g(); }\n}\n\
                    mod m {\n    #![expect(clippy::unwrap_used, reason = \"r\")]\n}\n\
                    fn c() {\n    #[expect(clippy::unwrap_used, reason = \"r\")]\n    let v = x.unwrap();\n}\n\
                    #[expect(clippy::too_many_lines, reason = \"r\")]\nfn d() {}\n\
                    #[expect(unused, reason = \"r\")]\nfn e() {}\n\
                    #[cfg(test)]\nmod tests {\n    #[expect(clippy::unwrap_used, reason = \"r\")]\n    fn t() {}\n}\n\
                    #[cfg(feature = \"selftest\")]\n#[expect(clippy::unwrap_used, reason = \"r\")]\nfn probe() {}\n";
        assert_eq!(lines(code), ["1", "2", "6", "8", "12"]);
    }
}
