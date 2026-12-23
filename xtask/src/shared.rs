//! The check of the crates two apps share (docs/phase-15.md, G8): a crate whose Cargo.toml has the table
//! `[package.metadata.shared]` is one that Tapa builds too (E204). It may not depend on `ide-product`, name either app
//! in its code, or depend outside a feature on a workspace crate that is not shared, so no way back to copies opens; a
//! shared crate keeps a fixed version (`crate::versions`). No member at all depends on a crate of `../tapa`, so the
//! repositories depend one way only.

use std::collections::BTreeSet;
use std::path::Path;

use proc_macro2::{TokenStream, TokenTree};
use serde_json::Value;

use crate::deps::HACK;
use crate::source::{Build, Cx, Hooks, Workspace, line, walk};

/// The crate with the product's names and identifiers, which only crates of one app may use (E18).
const PRODUCT: &str = "ide-product";

/// The display names of the apps that build the shared crates.
const NAMES: [&str; 2] = ["Dango", "Tapa"];

/// A workspace member as the gate sees it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Member {
    pub(crate) name: String,
    /// The member's folder from the workspace root, with `/`; empty for the root package.
    pub(crate) dir: String,
    pub(crate) shared: bool,
    /// Its normal and build dependencies that are not optional, by package name.
    pub(crate) required: Vec<String>,
    /// Its dependencies of any kind whose path lies in the sibling checkout `../tapa`, by package name.
    pub(crate) from_tapa: Vec<String>,
}

/// The members of the workspace in `metadata`, whose root is `root`.
pub(crate) fn members(metadata: &Value, root: &Path) -> Vec<Member> {
    let packages = metadata["packages"].as_array().cloned().unwrap_or_default();
    let tapa = root.parent().unwrap_or(root).join("tapa");
    packages
        .iter()
        .map(|package| {
            let manifest = Path::new(package["manifest_path"].as_str().unwrap_or_default());
            let dir = crate::source::relative(root, manifest.parent().unwrap_or(manifest));
            let required = package["dependencies"]
                .as_array()
                .map(|all| {
                    all.iter()
                        .filter(|d| d["kind"].as_str() != Some("dev") && d["optional"].as_bool() != Some(true))
                        .filter_map(|d| d["name"].as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let from_tapa = package["dependencies"]
                .as_array()
                .map(|all| {
                    all.iter()
                        .filter(|d| {
                            d["path"]
                                .as_str()
                                .is_some_and(|path| Path::new(path).starts_with(&tapa))
                        })
                        .filter_map(|d| d["name"].as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            Member {
                name: package["name"].as_str().unwrap_or_default().to_string(),
                dir,
                shared: !package["metadata"]["shared"].is_null(),
                required,
                from_tapa,
            }
        })
        .collect()
}

/// What the shared `members` break, their sources read from `ws`, and how many are shared.
pub(crate) fn review(members: &[Member], ws: &Workspace) -> (usize, Vec<String>) {
    let mut problems = Vec::new();
    let shared: BTreeSet<&str> = members.iter().filter(|m| m.shared).map(|m| m.name.as_str()).collect();
    let in_workspace: BTreeSet<&str> = members.iter().map(|m| m.name.as_str()).collect();
    for member in members {
        problems.extend(member.from_tapa.iter().map(|dependency| {
            format!(
                "{}: depends on {dependency} in ../tapa; Tapa builds from Dango, never the other way (E204, G11)",
                member.name
            )
        }));
    }
    for member in members.iter().filter(|m| m.shared) {
        for dependency in &member.required {
            if dependency == PRODUCT {
                problems.push(format!(
                    "{}: a shared crate depends on {PRODUCT}; take the name and identifiers from \
                     ide_core::identity (G2)",
                    member.name
                ));
            } else if dependency != HACK
                && in_workspace.contains(dependency.as_str())
                && !shared.contains(dependency.as_str())
            {
                problems.push(format!(
                    "{}: a shared crate depends on {dependency}, which is not shared; mark it shared or make the \
                     dependency optional behind a feature (G5, G8)",
                    member.name
                ));
            }
        }
        let prefix = if member.dir.is_empty() {
            "src/".to_string()
        } else {
            format!("{}/", member.dir)
        };
        for source in ws.files.iter().filter(|s| s.relative.starts_with(&prefix)) {
            let mut names = Names::default();
            walk(source, None, &mut names);
            problems.extend(names.found.into_iter().map(|(at, name)| {
                format!(
                    "{}:{at}: a shared crate names the app {name}; take it from ide_core::identity (G2, G8)",
                    source.relative
                )
            }));
        }
    }
    (shared.len(), problems)
}

/// The lines where code outside tests holds an app's name, with the name.
#[derive(Default)]
struct Names {
    found: BTreeSet<(usize, &'static str)>,
}

impl Names {
    fn look(&mut self, cx: &Cx, text: &str, at: usize) {
        if cx.build() == Build::Test {
            return;
        }
        if let Some(name) = app_name(text) {
            self.found.insert((at, name));
        }
    }

    fn tokens(&mut self, cx: &Cx, tokens: TokenStream) {
        for token in tokens {
            match token {
                TokenTree::Group(group) => self.tokens(cx, group.stream()),
                TokenTree::Ident(ident) => self.look(cx, &ident.to_string(), line(ident.span())),
                TokenTree::Literal(literal) => self.look(cx, &literal.to_string(), line(literal.span())),
                TokenTree::Punct(_) => {}
            }
        }
    }
}

impl Hooks for Names {
    fn item(&mut self, cx: &Cx, item: &syn::Item) {
        let ident = match item {
            syn::Item::Const(i) => Some(&i.ident),
            syn::Item::Enum(i) => Some(&i.ident),
            syn::Item::Fn(i) => Some(&i.sig.ident),
            syn::Item::Mod(i) => Some(&i.ident),
            syn::Item::Static(i) => Some(&i.ident),
            syn::Item::Struct(i) => Some(&i.ident),
            syn::Item::Trait(i) => Some(&i.ident),
            syn::Item::Type(i) => Some(&i.ident),
            _ => None,
        };
        if let Some(ident) = ident {
            self.look(cx, &ident.to_string(), line(ident.span()));
        }
    }

    fn expr(&mut self, cx: &Cx, expr: &syn::Expr) {
        if let syn::Expr::Lit(literal) = expr
            && let syn::Lit::Str(text) = &literal.lit
        {
            self.look(cx, &text.value(), line(text.span()));
        }
    }

    fn path(&mut self, cx: &Cx, path: &syn::Path) {
        for segment in &path.segments {
            self.look(cx, &segment.ident.to_string(), line(segment.ident.span()));
        }
    }

    fn field(&mut self, cx: &Cx, field: &syn::Field) {
        if let Some(ident) = &field.ident {
            self.look(cx, &ident.to_string(), line(ident.span()));
        }
    }

    fn mac(&mut self, cx: &Cx, mac: &syn::Macro) {
        self.tokens(cx, mac.tokens.clone());
    }
}

/// The app `text` names, in any case, as a word of its own; `_` and digits separate words, so `tapa_theme` counts.
fn app_name(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    NAMES.into_iter().find(|name| {
        let wanted = name.to_lowercase();
        lower.match_indices(&wanted).any(|(at, _)| {
            let letter = |c: Option<char>| c.is_some_and(char::is_alphabetic);
            !letter(lower[..at].chars().next_back()) && !letter(lower[at + wanted.len()..].chars().next())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    fn member(name: &str, shared: bool, required: &[&str]) -> Member {
        Member {
            name: name.into(),
            dir: format!("crates/{name}"),
            shared,
            required: required.iter().map(ToString::to_string).collect(),
            from_tapa: Vec::new(),
        }
    }

    #[test]
    fn an_app_name_counts_as_a_word_in_any_case() {
        assert_eq!(app_name("Dango"), Some("Dango"));
        assert_eq!(app_name("\".dango\""), Some("Dango"));
        assert_eq!(app_name("tapa_theme"), Some("Tapa"));
        assert_eq!(app_name("fandango"), None);
        assert_eq!(app_name("metapackage"), None);
    }

    #[test]
    fn members_read_the_marker_and_leave_out_optional_and_dev_dependencies() {
        let metadata = serde_json::json!({"packages": [
            {"name": "ide-a", "manifest_path": "/r/crates/ide-a/Cargo.toml", "metadata": {"shared": {}},
             "dependencies": [
                {"name": "ide-b", "kind": null, "optional": false},
                {"name": "ide-c", "kind": null, "optional": true},
                {"name": "ide-d", "kind": "dev", "optional": false},
                {"name": "ide-e", "kind": "build", "optional": false},
                {"name": "term-f", "kind": "dev", "optional": false, "path": "/tapa/crates/term-f"},
                {"name": "ide-g", "kind": null, "optional": false, "path": "/r/crates/ide-g"}
            ]},
            {"name": "ide-app", "manifest_path": "/r/Cargo.toml", "metadata": null, "dependencies": []}
        ]});
        let members = members(&metadata, Path::new("/r"));
        let mut expected = member("ide-a", true, &["ide-b", "ide-e", "ide-g"]);
        expected.from_tapa = vec!["term-f".into()];
        assert_eq!(members[0], expected);
        assert_eq!((members[1].dir.as_str(), members[1].shared), ("", false));
    }

    #[test]
    fn a_shared_crate_may_not_reach_the_product_or_a_crate_of_one_app() {
        let members = [
            member("ide-a", true, &["ide-product", "ide-b", "ide-c", HACK, "serde"]),
            member("ide-b", false, &[]),
            member("ide-c", true, &[]),
            member("ide-product", false, &[]),
            member("ide-d", false, &["ide-product", "ide-b"]),
            member(HACK, false, &[]),
        ];
        let (shared, problems) = review(&members, &snippets(&[]));
        assert_eq!(shared, 2);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].starts_with("ide-a: a shared crate depends on ide-product"));
        assert!(problems[1].starts_with("ide-a: a shared crate depends on ide-b, which is not shared"));
    }

    #[test]
    fn no_member_depends_on_a_crate_of_tapa() {
        let mut app = member("ide-app", false, &[]);
        app.from_tapa = vec!["term-x".into()];
        let (_, problems) = review(&[app], &snippets(&[]));
        assert_eq!(
            problems,
            ["ide-app: depends on term-x in ../tapa; Tapa builds from Dango, never the other way (E204, G11)"]
        );
    }

    #[test]
    fn an_app_name_in_code_fails_but_not_in_comments_tests_or_crates_of_one_app() {
        let code = "//! Dango's own\nconst A: &str = \"Tapa\";\nfn f() { json!({\"agent\": \"dango/1\"}); }\n\
                    fn tapa_theme() {}\n#[cfg(test)]\nmod tests { const T: &str = \"Dango\"; }\n";
        let ws = snippets(&[
            ("crates/ide-a/src/lib.rs", code),
            ("crates/ide-a/tests/it.rs", "const T: &str = \"Tapa\";\n"),
            ("crates/ide-a/build.rs", "fn main() { let _ = \"dango\"; }\n"),
            ("crates/ide-b/src/lib.rs", code),
        ]);
        let (_, problems) = review(&[member("ide-a", true, &[]), member("ide-b", false, &[])], &ws);
        assert_eq!(
            problems,
            [
                "crates/ide-a/src/lib.rs:2: a shared crate names the app Tapa; take it from ide_core::identity (G2, G8)",
                "crates/ide-a/src/lib.rs:3: a shared crate names the app Dango; take it from ide_core::identity (G2, G8)",
                "crates/ide-a/src/lib.rs:4: a shared crate names the app Tapa; take it from ide_core::identity (G2, G8)",
                "crates/ide-a/build.rs:1: a shared crate names the app Dango; take it from ide_core::identity (G2, G8)",
            ]
        );
    }
}
