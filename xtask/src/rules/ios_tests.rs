//! No `#[test]` where only an iOS build compiles it (E522): the tests run on the Mac, so one in such a module neither
//! runs nor has to compile. The logic it is about belongs in a module the Mac builds.

use std::collections::HashMap;

use syn::punctuated::Punctuated;
use syn::{Attribute, Item, Meta, Token};

use crate::source::{Workspace, line, name};

/// A module by its crate's root file and its path in it.
type Module = (String, Vec<String>);

/// The tests of `ws` that no build on the Mac compiles, as `path:line: what`.
pub(super) fn never_run(ws: &Workspace) -> Vec<String> {
    let mut declared: HashMap<Module, bool> = HashMap::new();
    for source in &ws.files {
        let Some(place) = &source.place else { continue };
        if only_on_ios(&source.syntax.attrs) {
            declared.insert((place.krate.clone(), place.module.clone()), true);
        }
        declarations(&source.syntax.items, &place.krate, &place.module, &mut declared);
    }
    let mut problems = Vec::new();
    for source in &ws.files {
        let Some(place) = &source.place else { continue };
        let outer = (0..=place.module.len()).any(|depth| {
            let module = (place.krate.clone(), place.module[..depth].to_vec());
            declared.get(&module) == Some(&true)
        });
        tests(&source.syntax.items, outer, &mut |test| {
            problems.push(format!(
                "{}:{}: the test {} never runs, as only iOS builds its module: move what it checks into a module the \
                 Mac builds too (E522)",
                source.relative,
                line(test.sig.ident.span()),
                name(&test.sig.ident)
            ));
        });
    }
    problems
}

/// Notes of each module declared in `items`, at `module` of `krate`, whether only iOS builds it; one declared a second
/// time for the Mac is built there.
fn declarations(items: &[Item], krate: &str, module: &[String], declared: &mut HashMap<Module, bool>) {
    for item in items {
        let Item::Mod(item) = item else { continue };
        let mut inner = module.to_vec();
        inner.push(name(&item.ident));
        let only = only_on_ios(&item.attrs);
        (declared.entry((krate.to_owned(), inner.clone())))
            .and_modify(|known| *known &= only)
            .or_insert(only);
        if let Some((_, content)) = &item.content {
            declarations(content, krate, &inner, declared);
        }
    }
}

/// Hands `found` each test in `items` that only iOS builds, all of them when that holds for the module `outer` them.
fn tests(items: &[Item], outer: bool, found: &mut impl FnMut(&syn::ItemFn)) {
    for item in items {
        match item {
            Item::Mod(item) => {
                if let Some((_, content)) = &item.content {
                    tests(content, outer || only_on_ios(&item.attrs), found);
                }
            }
            Item::Fn(item) if is_test(&item.attrs) && (outer || only_on_ios(&item.attrs)) => found(item),
            _ => {}
        }
    }
}

fn is_test(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .any(|attr| attr.path().segments.last().is_some_and(|last| last.ident == "test"))
}

/// Whether the `cfg` attributes among `attrs` build their item for iOS and in no build on the Mac, its tests included.
fn only_on_ios(attrs: &[Attribute]) -> bool {
    let predicates: Vec<Meta> = attrs
        .iter()
        .filter(|attr| attr.path().is_ident("cfg"))
        .filter_map(|attr| attr.parse_args::<Meta>().ok())
        .collect();
    let built = |system: &str| predicates.iter().all(|predicate| may_hold(predicate, system, true));
    built("ios") && !built("macos")
}

/// Whether `predicate` can be `wanted` on `system`; what else than the system it asks about can be either.
fn may_hold(predicate: &Meta, system: &str, wanted: bool) -> bool {
    match predicate {
        Meta::NameValue(pair) if pair.path.is_ident("target_os") => match &pair.value {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(value),
                ..
            }) => (value.value() == system) == wanted,
            _ => true,
        },
        Meta::List(list) => {
            let Ok(inner) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) else {
                return true;
            };
            let mut each = inner.iter();
            if list.path.is_ident("not") {
                each.all(|meta| may_hold(meta, system, !wanted))
            } else if list.path.is_ident(if wanted { "all" } else { "any" }) {
                each.all(|meta| may_hold(meta, system, wanted))
            } else if list.path.is_ident(if wanted { "any" } else { "all" }) {
                each.any(|meta| may_hold(meta, system, wanted))
            } else {
                true
            }
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    const TEST: &str = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";

    #[test]
    fn a_test_below_an_ios_module_is_refused_across_files() {
        let ws = snippets(&[
            (
                "crates/ide-x/src/main.rs",
                "#[cfg(target_os = \"ios\")]\nmod voice;\n#[cfg_attr(not(target_os = \"ios\"), expect(dead_code))]\n\
                 mod digest;\n",
            ),
            ("crates/ide-x/src/voice.rs", "mod tools;\n"),
            ("crates/ide-x/src/voice/tools.rs", TEST),
            ("crates/ide-x/src/digest.rs", TEST),
        ]);
        let problems = never_run(&ws);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].starts_with("crates/ide-x/src/voice/tools.rs:4: the test t never runs"));
    }

    #[test]
    fn a_module_the_tests_on_the_mac_build_too_may_hold_tests() {
        let built = |cfg: &str| {
            let root = format!("#[cfg({cfg})]\nmod a;\n");
            let ws = snippets(&[("crates/ide-x/src/lib.rs", &root), ("crates/ide-x/src/a.rs", TEST)]);
            never_run(&ws).is_empty()
        };
        assert!(built("any(target_os = \"ios\", test)"));
        assert!(built("not(target_os = \"ios\")"));
        assert!(built("target_os = \"linux\""), "a server's tests run on Linux");
        assert!(built("any(target_os = \"ios\", target_os = \"macos\")"));
        assert!(!built("all(target_os = \"ios\", test)"));
        assert!(!built("not(not(target_os = \"ios\"))"));
        assert!(!built("not(any(target_os = \"macos\", target_os = \"linux\"))"));
    }

    #[test]
    fn inline_modules_functions_and_whole_files_count_as_well() {
        let ws = snippets(&[
            (
                "crates/ide-x/src/lib.rs",
                "mod a;\n#[cfg(target_os = \"ios\")]\nmod b {\n    #[test]\n    fn inline() {}\n}\n\
                 #[cfg(target_os = \"ios\")]\n#[test]\nfn alone() {}\n#[test]\nfn runs() {}\n",
            ),
            (
                "crates/ide-x/src/a.rs",
                "#![cfg(target_os = \"ios\")]\n#[test]\nfn whole() {}\n",
            ),
        ]);
        let problems = never_run(&ws).join("\n");
        for test in ["inline", "alone", "whole"] {
            assert!(
                problems.contains(&format!("the test {test} never runs")),
                "{test}: {problems}"
            );
        }
        assert!(!problems.contains("the test runs"), "{problems}");
    }

    #[test]
    fn a_module_with_a_file_for_each_system_is_left_alone() {
        let ws = snippets(&[
            (
                "crates/ide-x/src/lib.rs",
                "#[cfg(target_os = \"ios\")]\n#[path = \"ios.rs\"]\nmod a;\n#[cfg(not(target_os = \"ios\"))]\n\
                 #[path = \"mac.rs\"]\nmod a;\n",
            ),
            ("crates/ide-x/src/ios.rs", ""),
            ("crates/ide-x/src/mac.rs", TEST),
        ]);
        assert!(never_run(&ws).is_empty());
    }
}
