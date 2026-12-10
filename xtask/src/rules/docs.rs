//! The documentation the workspace asks for: every crate root and every public module says what it is, in a `//!`
//! at its top or a `///` on its declaration. Items inside need none; the compiler's `missing_docs` is off, since it
//! asked a line for every field and produced comments that only repeated the name.

use std::collections::HashMap;

use crate::source::{Build, Workspace};

/// A module's declaration: whether it is public and whether a doc comment sits on it.
struct Declared {
    public: bool,
    documented: bool,
}

/// The crate roots and public modules of the production code of `ws` that are not documented, as `path: what`.
pub(super) fn undocumented(ws: &Workspace) -> Vec<String> {
    let mut declared: HashMap<(String, Vec<String>), Declared> = HashMap::new();
    let mut problems = Vec::new();
    for source in ws.files.iter().filter(|s| is_shipped(s)) {
        let Some(place) = &source.place else { continue };
        declarations(
            &source.syntax.items,
            &place.krate,
            &place.module,
            &source.relative,
            &mut declared,
            &mut problems,
        );
    }
    for source in ws.files.iter().filter(|s| is_shipped(s)) {
        let Some(place) = &source.place else { continue };
        if has_doc(&source.syntax.attrs) {
            continue;
        }
        if source.relative == place.krate {
            problems.push(format!(
                "{}: the crate root has no //! saying what the crate is",
                source.relative
            ));
        } else if let Some(declaration) = declared.get(&(place.krate.clone(), place.module.clone()))
            && declaration.public
            && !declaration.documented
        {
            problems.push(format!(
                "{}: a public module with neither //! nor /// on its `mod`",
                source.relative
            ));
        }
    }
    problems
}

/// Records the `mod` items in `items`, at `module` of `krate`, and checks the public inline ones right away.
fn declarations(
    items: &[syn::Item],
    krate: &str,
    module: &[String],
    path: &str,
    declared: &mut HashMap<(String, Vec<String>), Declared>,
    problems: &mut Vec<String>,
) {
    for item in items {
        let syn::Item::Mod(item) = item else { continue };
        if is_test_only(&item.attrs) {
            continue;
        }
        let mut inner = module.to_vec();
        inner.push(item.ident.to_string());
        let public = matches!(item.vis, syn::Visibility::Public(_));
        let documented = has_doc(&item.attrs);
        if let Some((_, content)) = &item.content {
            // syn keeps an inline module's `//!` among the attributes of its `mod` item.
            if public && !documented {
                problems.push(format!("{path}: public module `{}` without a doc comment", item.ident));
            }
            declarations(content, krate, &inner, path, declared, problems);
        } else {
            declared.insert((krate.to_string(), inner), Declared { public, documented });
        }
    }
}

/// Whether `source` is built into the product, not a test or a program a test runs.
fn is_shipped(source: &crate::source::Source) -> bool {
    source.build == Build::Production && !source.relative.contains("/tests/")
}

/// Whether `attrs` hold a doc comment or a `doc` attribute.
fn has_doc(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| attr.path().is_ident("doc"))
}

/// Whether `attrs` build the item only for tests or the self-test.
fn is_test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr.meta.require_list().is_ok_and(|list| {
                list.tokens
                    .to_string()
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .any(|w| w == "test" || w == "selftest")
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    #[test]
    fn crate_roots_and_public_modules_need_docs_private_ones_do_not() {
        let ws = snippets(&[
            (
                "crates/ide-x/src/lib.rs",
                "//! A crate.\n/// Documented.\npub mod a;\npub mod b;\nmod c;\npub mod d;\n\
                 pub mod e {\n    pub fn f() {}\n}\n/// Inline.\npub mod g {}\n#[cfg(test)]\npub mod h {}\n",
            ),
            ("crates/ide-x/src/a.rs", "pub fn a() {}\n"),
            ("crates/ide-x/src/b.rs", "pub fn b() {}\n"),
            ("crates/ide-x/src/c.rs", "pub fn c() {}\n"),
            ("crates/ide-x/src/d.rs", "//! Says what d is.\npub fn d() {}\n"),
            ("crates/ide-y/src/lib.rs", "pub fn y() {}\n"),
        ]);
        let mut problems = undocumented(&ws);
        problems.sort();
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems[0].starts_with("crates/ide-x/src/b.rs"));
        assert!(problems[1].contains("`e`"));
        assert!(problems[2].starts_with("crates/ide-y/src/lib.rs"));
    }
}
