//! What the self-test reads from and does with the parts of `changes.rs`, kept out of its production code.

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSStackView, NSView, NSWindow};

use super::*;

/// What the self-test reads of an editor's change marks.
pub struct Seen {
    /// The file's last commit is known.
    pub head: bool,
    /// The marks compare with the index, in a folder the user trusts (E365).
    pub index: bool,
    /// Each hunk's mark, with removals as `RemovedAbove`, and its lines.
    pub hunks: Vec<(Mark, Range<usize>)>,
    /// Each staged hunk's mark and its lines in the index.
    pub staged: Vec<(Mark, Range<usize>)>,
    /// The replaced lines the popover shows, while it is shown.
    pub popover: Option<String>,
}

/// The hunks of `view` as kinds and line ranges, and the text of the popover's hunk, for the self-test.
pub fn seen(view: &EditorTextView) -> Seen {
    let marks = view.ivars().marks.borrow();
    let listed = |hunks: &[LineHunk]| hunks.iter().map(|h| (kind(h), h.new.clone())).collect();
    let popover = marks
        .popover
        .as_ref()
        .filter(|p| p.isShown())
        .and(marks.shown.as_ref())
        .map(|shown| shown.base_lines.clone());
    Seen {
        head: marks.head.is_some(),
        index: marks.index.is_some(),
        hunks: listed(&marks.hunks),
        staged: marks
            .index
            .as_ref()
            .map_or_else(Vec::new, |index| listed(&index.staged)),
        popover,
    }
}

/// The popover's window while it shows, for a picture.
pub fn popover_window(view: &EditorTextView) -> Option<Retained<NSWindow>> {
    popover_buttons(view).map(|(window, _)| window)
}

/// The titles of the popover's buttons in order, while it shows.
pub fn popover_titles(view: &EditorTextView) -> Option<Vec<String>> {
    popover_buttons(view).map(|(_, buttons)| buttons.iter().map(|b| b.title().to_string()).collect())
}

/// Clicks the popover's button titled `title` as the mouse would; whether it showed.
pub fn press_popover_button(view: &EditorTextView, title: &str) -> bool {
    let Some(button) =
        popover_buttons(view).and_then(|(_, buttons)| buttons.into_iter().find(|b| b.title().to_string() == title))
    else {
        return false;
    };
    // SAFETY: A click without a sender, which sends the button's action to its target as the mouse would.
    unsafe { button.performClick(None) };
    true
}

/// The popover's window and every button in it, in order.
fn popover_buttons(view: &EditorTextView) -> Option<(Retained<NSWindow>, Vec<Retained<NSButton>>)> {
    let marks = view.ivars().marks.borrow();
    let content = marks.popover.as_ref()?.contentViewController()?.view();
    let stack = content.subviews().firstObject()?.downcast::<NSStackView>().ok()?;
    let mut buttons = Vec::new();
    collect_buttons(&stack, &mut buttons);
    Some((stack.window()?, buttons))
}

fn collect_buttons(view: &NSView, buttons: &mut Vec<Retained<NSButton>>) {
    for child in view.subviews().iter() {
        match child.downcast::<NSButton>() {
            Ok(button) => buttons.push(button),
            Err(child) => collect_buttons(&child, buttons),
        }
    }
}
