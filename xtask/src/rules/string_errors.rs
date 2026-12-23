//! The ratchet (E335) on errors as a bare `String` across the workspace's crates and the app: a `Result<_, String>`
//! loses the cause on the way up, so every crate boundary carries a typed error instead.

use std::collections::BTreeMap;

use syn::{GenericArgument, PathArguments, PathSegment, Type};

use crate::source::{Build, Cx, Hooks, Workspace, walk};

/// The `Result<_, String>` in the production code of `crates/` and `src/`, by crate folder.
pub(super) fn count(ws: &Workspace) -> BTreeMap<String, usize> {
    let mut found = BTreeMap::new();
    for source in ws.files.iter().filter(|source| source.place.is_some()) {
        let Some(owner) = owner(&source.relative) else {
            continue;
        };
        let mut hooks = StringErrors::default();
        walk(source, Some(&ws.index), &mut hooks);
        if hooks.0 > 0 {
            *found.entry(owner).or_default() += hooks.0;
        }
    }
    found
}

/// The crate folder of the file at `relative` that the ratchets on errors cover, `src` for the app's own code.
pub(super) fn owner(relative: &str) -> Option<String> {
    if relative.starts_with("src/") {
        return Some("src".to_string());
    }
    let rest = relative.strip_prefix("crates/")?;
    rest.split_once('/').map(|(name, _)| name.to_string())
}

/// Whether `segment` is a `Result` whose error is a bare `String`.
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

/// How often production code names a `Result<_, String>`.
#[derive(Default)]
struct StringErrors(usize);

impl Hooks for StringErrors {
    fn path(&mut self, cx: &Cx, path: &syn::Path) {
        if cx.build() != Build::Production {
            return;
        }
        self.0 += path.segments.iter().filter(|segment| is_string_error(segment)).count();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    #[test]
    fn production_code_of_crates_and_the_app_counts_and_tests_do_not() {
        let ws = snippets(&[
            ("src/main.rs", "mod a;\nfn m() -> Result<(), String> { Ok(()) }\n"),
            (
                "src/a.rs",
                "fn a(f: impl FnOnce(Result<u8, String>)) -> Result<u8, std::string::String> {}\n\
                 fn b() -> io::Result<String> {}\nfn c() -> Result<String, Error> {}\n\
                 #[cfg(test)]\nmod tests {\n    fn t() -> Result<(), String> { Ok(()) }\n}\n\
                 #[cfg(feature = \"selftest\")]\nfn p() -> Result<(), String> { Ok(()) }\n",
            ),
            (
                "crates/ide-x/src/lib.rs",
                "pub fn x() -> Result<(), String> { Ok(()) }\n",
            ),
            ("crates/ide-x/tests/t.rs", "fn t() -> Result<(), String> { Ok(()) }\n"),
            ("xtask/src/main.rs", "fn x() -> Result<(), String> { Ok(()) }\n"),
        ]);
        let found = count(&ws);
        assert_eq!(found.get("src"), Some(&3));
        assert_eq!(found.get("ide-x"), Some(&1));
        assert_eq!(found.len(), 2);
    }
}
