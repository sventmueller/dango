//! Editor reactions to settings, matched against their declarations at the serialization boundary, and the zoom of an
//! editor's text.

use ide_core::settings::keys;
use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use crate::opening::set_font_size;
use crate::view::{EditorTextView, State};
use crate::{auto_save, blame, highlight, line_diagnostics, long_lines, minimap, sticky, vim, whitespace};

/// The smallest size the settings offer for the code.
pub const FONT_MIN: f64 = 8.0;
/// The largest size the settings offer for the code.
pub const FONT_MAX: f64 = 36.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    Minimap,
    StickyLines,
    LineDiagnostics,
    Whitespace,
    Blame,
    Vim,
    VimClipboard,
    BracketColors,
    Wrap,
    AutoSave,
}

impl Change {
    const ALL: [Change; 10] = [
        Self::Minimap,
        Self::StickyLines,
        Self::LineDiagnostics,
        Self::Whitespace,
        Self::Blame,
        Self::Vim,
        Self::VimClipboard,
        Self::BracketColors,
        Self::Wrap,
        Self::AutoSave,
    ];

    fn named(name: &str) -> Option<Self> {
        [
            (crate::keys::MINIMAP.declared().name, Self::Minimap),
            (crate::keys::STICKY_SCROLL_LINES.declared().name, Self::StickyLines),
            (
                crate::keys::DIAGNOSTICS_AT_LINE_END.declared().name,
                Self::LineDiagnostics,
            ),
            (crate::keys::SHOW_WHITESPACE.declared().name, Self::Whitespace),
            (crate::keys::BLAME_AT_LINE_END.declared().name, Self::Blame),
            (crate::keys::VIM_MODE.declared().name, Self::Vim),
            (crate::keys::VIM_CLIPBOARD.declared().name, Self::VimClipboard),
            (crate::keys::BRACKET_COLORS.declared().name, Self::BracketColors),
            (crate::keys::WRAP_LINES.declared().name, Self::Wrap),
            (crate::keys::AUTO_SAVE.declared().name, Self::AutoSave),
        ]
        .into_iter()
        .find_map(|(key, change)| (key == name).then_some(change))
    }
}

/// Follows the settings `names`, as the app wrote them, in every open editor of `cx`.
pub fn apply(cx: &State, names: &[String]) {
    if names.iter().any(|name| name == keys::FONT_SIZE.declared().name) {
        follow_font_size(cx);
    }
    for change in names.iter().filter_map(|name| Change::named(name)) {
        follow(cx, change);
    }
    settle(cx);
}

/// Follows every setting of the editor, as after a change whose names are not known.
pub fn apply_all() {
    let cx = &crate::host::state();
    follow_font_size(cx);
    for change in Change::ALL {
        follow(cx, change);
    }
    settle(cx);
}

fn follow_font_size(cx: &State) {
    let size = crate::host::settings().font_size;
    for view in cx.editors().live() {
        set_font_size(&view, size);
        crate::excerpt::text_size_changed(&view);
    }
}

fn follow(cx: &State, change: Change) {
    match change {
        Change::Minimap => minimap::forget(cx),
        Change::StickyLines => sticky::forget(cx),
        Change::LineDiagnostics => line_diagnostics::forget(cx),
        Change::Whitespace => whitespace::forget(cx),
        Change::Blame => blame::forget(),
        Change::Vim => {
            cx.editor().vim.forget();
            for view in cx.editors().live() {
                vim::attach(&view);
            }
        }
        Change::VimClipboard => {
            for view in cx.editors().live() {
                vim::forget_clipboard(&view);
            }
        }
        Change::Wrap => long_lines::follow_setting(cx),
        Change::AutoSave => auto_save::follow_setting(cx),
        Change::BracketColors => {
            for view in cx.editors().live() {
                highlight::recolor_all(&view);
            }
        }
    }
}

fn settle(cx: &State) {
    for view in cx.editors().live() {
        minimap::follow_setting(cx, &view);
        sticky::refresh(&view);
        line_diagnostics::refresh(&view);
    }
}

/// The open editor that `responder`, the view with the keyboard, belongs to: its text, a field of its find bar or the
/// panel that rewrites its selection.
fn around(cx: &State, responder: &NSView) -> Option<Retained<EditorTextView>> {
    cx.editors().live().into_iter().find(|editor| {
        let text = match editor.enclosingScrollView() {
            Some(scroll) => responder.isDescendantOf(&scroll),
            None => responder.isDescendantOf(editor),
        };
        text || crate::rewrite::holds(editor, responder)
    })
}

/// Whether `responder` is in an editor.
pub fn holds(responder: &NSView) -> bool {
    around(&crate::host::state(), responder).is_some()
}

/// Shows the text of the editor around `responder` `change` points larger, within the settings' range, or at the
/// settings' size again for a change of 0; the settings stay as they are.
pub fn zoom(responder: &NSView, change: f64) {
    let Some(view) = around(&crate::host::state(), responder) else {
        return;
    };
    let size = if change == 0.0 {
        crate::host::settings().font_size
    } else {
        (view.ivars().font_size.get() + change).clamp(FONT_MIN, FONT_MAX)
    };
    set_font_size(&view, size);
    crate::excerpt::text_size_changed(&view);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialized_names_keep_their_editor_reactions() {
        for (name, expected) in [
            ("minimap", Change::Minimap),
            ("stickyScrollLines", Change::StickyLines),
            ("diagnosticsAtLineEnd", Change::LineDiagnostics),
            ("showWhitespace", Change::Whitespace),
            ("blameAtLineEnd", Change::Blame),
            ("vimMode", Change::Vim),
            ("vimClipboard", Change::VimClipboard),
            ("bracketColors", Change::BracketColors),
            ("wrapLines", Change::Wrap),
            ("autoSave", Change::AutoSave),
        ] {
            assert_eq!(Change::named(name), Some(expected));
        }
        assert_eq!(Change::named("fontSize"), None);
        assert_eq!(Change::named(""), None);
    }
}
