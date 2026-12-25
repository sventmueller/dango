//! The rule on colours (E539): the app takes every colour from the table `ide_ui_common::paint`, so that a theme
//! reaches it. AppKit's named colours stay grey under a theme.

use syn::Expr;

use crate::source::{Build, Cx, Hooks, line};

/// The table itself, and the fallback of a colour that cannot be converted.
const TABLE: [&str; 2] = [
    "crates/ide-ui-common/src/paint.rs",
    "crates/ide-ui-common/src/colour.rs",
];

/// The colours no theme changes: nothing, and the ends of the scale for masks, shadows and text on a coloured ground.
const FIXED: [&str; 3] = ["clearColor", "blackColor", "whiteColor"];

/// The named colours production code asks AppKit for itself.
#[derive(Default)]
pub(super) struct Named {
    pub(super) problems: Vec<String>,
}

impl Hooks for Named {
    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        if cx.build() != Build::Production || TABLE.contains(&cx.source.relative.as_str()) {
            return;
        }
        let Expr::Path(path) = expr else { return };
        let resolved = cx.resolve(&path.path);
        let [.., class, name] = resolved.as_slice() else {
            return;
        };
        if class == "NSColor" && name.ends_with("Color") && !FIXED.contains(&name.as_str()) {
            let at = path.path.segments.last().map_or(0, |last| line(last.ident.span()));
            self.problems.push(format!(
                "{}:{at}: NSColor::{name} stays as it is under a theme; take the colour from ide_ui_common::paint (E539)",
                cx.source.relative
            ));
        }
    }
}
