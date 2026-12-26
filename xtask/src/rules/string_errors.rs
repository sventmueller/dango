//! The ceiling (E335) on errors as a bare `String` across the workspace's crates and the app: a `Result<_, String>`
//! loses the cause on the way up, so every crate boundary carries a typed error instead.

use syn::{GenericArgument, PathArguments, PathSegment, Type};

use crate::source::{Build, Cx, Hooks, line};

pub(super) fn is_string_error(segment: &PathSegment) -> bool {
    if segment.ident != "Result" {
        return false;
    }
    let PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return false;
    };
    let Some(GenericArgument::Type(Type::Path(error))) = arguments.args.last() else {
        return false;
    };
    arguments.args.len() >= 2
        && error.qself.is_none()
        && error
            .path
            .segments
            .last()
            .is_some_and(|last| last.ident == "String" && last.arguments.is_none())
}

/// The lines on which a file's production code names a `Result<_, String>`.
#[derive(Default)]
pub(super) struct StringErrors {
    pub(super) found: Vec<usize>,
}

impl Hooks for StringErrors {
    fn path(&mut self, cx: &Cx, path: &syn::Path) {
        if cx.build() != Build::Production || cx.krate().is_none() {
            return;
        }
        let errors = path.segments.iter().filter(|segment| is_string_error(segment));
        self.found.extend(errors.map(|segment| line(segment.ident.span())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    #[test]
    fn production_code_counts_and_tests_and_the_self_test_do_not() {
        let ws = snippets(&[
            ("src/main.rs", "mod a;\n"),
            (
                "src/a.rs",
                "fn a(f: impl FnOnce(Result<u8, String>)) -> Result<u8, std::string::String> {}\n\
                 fn b() -> io::Result<String> {}\nfn c() -> Result<String, Error> {}\n\
                 #[cfg(test)]\nmod tests {\n    fn t() -> Result<(), String> { Ok(()) }\n}\n\
                 #[cfg(feature = \"selftest\")]\nfn p() -> Result<(), String> { Ok(()) }\n",
            ),
        ]);
        let mut hooks = StringErrors::default();
        walk(ws.file("src/a.rs").unwrap(), Some(&ws.index), &mut hooks);
        assert_eq!(hooks.found, [1, 1]);
    }
}
