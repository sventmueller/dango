//! The ceiling on `unsafe` blocks outside the binding to Apple's UI frameworks: the app, its AppKit crates and the
//! iPhone app call AppKit and UIKit through objc2, where `unsafe` cannot be avoided; elsewhere each block is a place
//! the compiler's guarantees end, whose `// SAFETY:` reason nobody checks, so their number may only fall.

use syn::Expr;

use crate::source::{Build, Cx, Hooks, line};

/// The crate of the iPhone app, which binds UIKit as the app binds AppKit.
const COMPANION_IOS: &str = "crates/ide-companion-ios/";

/// The lines of the `unsafe` blocks in a file's production code outside the UI binding.
#[derive(Default)]
pub(super) struct UnsafeBlocks {
    pub(super) found: Vec<usize>,
}

impl Hooks for UnsafeBlocks {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        if let Expr::Unsafe(block) = expr
            && cx.build() == Build::Production
            && cx.krate().is_some()
            && !binds_ui(&cx.source.relative)
        {
            self.found.push(line(block.unsafe_token.span));
        }
    }
}

fn binds_ui(relative: &str) -> bool {
    relative.starts_with("src/") || super::in_app_ui_crate(relative) || relative.starts_with(COMPANION_IOS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{snippets, walk};

    fn lines(file: &str, code: &str) -> Vec<usize> {
        let ws = snippets(&[(file, code)]);
        let mut hooks = UnsafeBlocks::default();
        walk(ws.file(file).unwrap(), Some(&ws.index), &mut hooks);
        hooks.found
    }

    #[test]
    fn blocks_in_production_code_outside_the_ui_binding_count() {
        let code = "fn a() {\n    // SAFETY: r\n    unsafe { f() };\n    let v = unsafe { g() };\n}\n\
                    unsafe fn b() {}\n#[cfg(test)]\nmod tests {\n    fn t() { unsafe { f() } }\n}\n\
                    #[cfg(feature = \"selftest\")]\nfn probe() { unsafe { f() } }\n";
        assert_eq!(lines("crates/ide-core/src/lib.rs", code), [3, 4]);
        for ui in [
            "crates/ide-ui-git/src/lib.rs",
            "crates/ide-companion-ios/src/main.rs",
            "src/main.rs",
        ] {
            assert!(lines(ui, code).is_empty(), "{ui}");
        }
    }
}
