//! The ratchet on `unsafe` blocks outside the binding to Apple's UI frameworks: the app, its AppKit crates and the
//! iPhone app call AppKit and UIKit through objc2, where `unsafe` cannot be avoided; elsewhere each block is a place
//! the compiler's guarantees end, whose `// SAFETY:` reason nobody checks, so their number may only fall.

use std::collections::BTreeMap;

use syn::Expr;

use crate::source::{Build, Cx, Hooks};

/// The crate of the iPhone app, which binds UIKit as the app binds AppKit.
const COMPANION_IOS: &str = "crates/ide-companion-ios/";

/// The `unsafe` blocks of production code outside the UI binding, by crate folder.
#[derive(Default)]
pub(super) struct UnsafeBlocks {
    pub(super) found: BTreeMap<String, usize>,
}

impl Hooks for UnsafeBlocks {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        let relative = cx.source.relative.as_str();
        if !matches!(expr, Expr::Unsafe(_))
            || cx.build() != Build::Production
            || cx.krate().is_none()
            || binds_ui(relative)
        {
            return;
        }
        *self.found.entry(owner(relative)).or_default() += 1;
    }
}

/// Whether the file at `relative` belongs to the binding to AppKit or UIKit.
fn binds_ui(relative: &str) -> bool {
    relative.starts_with("src/") || super::in_app_ui_crate(relative) || relative.starts_with(COMPANION_IOS)
}

/// The crate folder of the file at `relative`: `crates/<name>`'s name, else its top folder.
fn owner(relative: &str) -> String {
    let mut parts = relative.split('/');
    match (parts.next(), parts.next()) {
        (Some("crates"), Some(name)) => name.to_string(),
        (Some(top), _) => top.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    fn count(file: &str, code: &str) -> usize {
        let ws = snippets(&[(file, code)]);
        let mut hooks = UnsafeBlocks::default();
        walk(ws.file(file).unwrap(), Some(&ws.index), &mut hooks);
        hooks.found.values().sum()
    }

    #[test]
    fn blocks_in_production_code_outside_the_ui_binding_count() {
        let code = "fn a() {\n    // SAFETY: r\n    unsafe { f() };\n    let v = unsafe { g() };\n}\n\
                    unsafe fn b() {}\n#[cfg(test)]\nmod tests {\n    fn t() { unsafe { f() } }\n}\n\
                    #[cfg(feature = \"selftest\")]\nfn probe() { unsafe { f() } }\n";
        assert_eq!(count("crates/ide-core/src/lib.rs", code), 2);
        assert_eq!(count("crates/ide-ui-git/src/lib.rs", code), 0);
        assert_eq!(count("crates/ide-companion-ios/src/main.rs", code), 0);
        assert_eq!(count("src/main.rs", code), 0);
        assert_eq!(owner("crates/ide-core/src/lib.rs"), "ide-core");
        assert_eq!(owner("xtask/src/main.rs"), "xtask");
    }
}
