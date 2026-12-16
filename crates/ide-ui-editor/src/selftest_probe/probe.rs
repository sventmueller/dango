//! What the self-test reads from and does with editors, through the code their commands run.

use std::path::Path;

use ide_document::recovery::RecoveryId;
use objc2::DefinedClass;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::{NSColor, NSFontAttributeName};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::util::{constant, ns};
use crate::{EditorTextView, changes, compare, conflict, editing, editor_for, style};
use ide_ui_common::workspace_host::{AsWorkspace, TabId};

#[cfg(feature = "lsp")]
pub use crate::line_diagnostics::busy_lines;
#[cfg(feature = "minimap")]
pub use crate::minimap::{click as click_minimap, probe as minimap};
#[cfg(feature = "sticky")]
pub use crate::sticky::{click as click_sticky, height as sticky_height, shown as sticky_shown};
pub use crate::vim::{
    carets as vim_carets, marked as vim_marked, mode as vim_mode, shown as vim_shown, types_ascii as vim_types_ascii,
};

/// Turns the Vim mode on or off in every editor, as its menu item does, for the self-test.
pub fn toggle_vim() {
    crate::vim::toggle(&crate::state());
}

/// The numbers the line number column of `view` shows, each with its top and height in the editor, for the self-test.
pub fn gutter_rows(view: &EditorTextView) -> Vec<(usize, f64, f64)> {
    crate::ruler::rows(view)
        .into_iter()
        .map(|row| (row.line, row.y, row.height))
        .collect()
}

/// How far above the first line on screen in `view` its line number column shows that line's number, in points on
/// screen, for the self-test.
pub fn gutter_offset(view: &EditorTextView) -> Option<f64> {
    let gutter = view.ivars().around.gutter.borrow().as_ref().and_then(Weak::load)?;
    gutter.offset_from(view)
}

/// The tooltips the line number column of `view` offers for what it drew last, each with the top of its place, for
/// the self-test.
pub fn gutter_tips(view: &EditorTextView) -> Vec<(f64, String)> {
    let gutter = view.ivars().around.gutter.borrow().as_ref().and_then(Weak::load);
    gutter.map(|gutter| gutter.offered_tips()).unwrap_or_default()
}

/// What the last test run with coverage says of each line of `view`, from 0, and whether its file changed since, as
/// the line number column asks for it, for the self-test.
pub fn coverage_lines(view: &EditorTextView) -> Option<(Vec<Option<bool>>, bool)> {
    let coverage = crate::host::tools().coverage(view)?;
    let lines = view.document().text().line_count();
    Some(((0..lines).map(|line| coverage.at(line)).collect(), coverage.stale()))
}

/// Whether the line number column of `view` holds a test's symbol whole before the numbers, for the self-test.
pub fn gutter_holds_test_symbol(view: &EditorTextView) -> bool {
    view.ivars()
        .around
        .gutter
        .borrow()
        .as_ref()
        .and_then(Weak::load)
        .is_some_and(|gutter| gutter.holds_test_symbol())
}

/// Shows or hides the find bar over `view` as the Find menu's items do, for the self-test.
pub fn show_find_bar(view: &EditorTextView, shown: bool) {
    use objc2::MainThreadOnly;
    use objc2_app_kit::NSTextFinderAction;
    let item = objc2_app_kit::NSMenuItem::new(view.mtm());
    let action = if shown {
        NSTextFinderAction::ShowFindInterface
    } else {
        NSTextFinderAction::HideFindInterface
    };
    item.setTag(action.0);
    // SAFETY: A menu item tagged with a finder action, the sender the Find menu's items are.
    unsafe { view.performTextFinderAction(Some(&item)) };
}

/// Whether the find bar shows over `view`, and how far down its scroll view shows the top of the text, for the
/// self-test.
pub fn find_bar(view: &EditorTextView) -> (bool, f64) {
    use objc2_app_kit::NSTextFinderBarContainer;
    view.enclosingScrollView().map_or((false, 0.0), |scroll| {
        (
            NSTextFinderBarContainer::isFindBarVisible(&*scroll),
            -scroll.contentView().bounds().origin.y,
        )
    })
}

/// The logical lines `view` shows, the first to the last on screen, for the self-test.
pub fn visible_line_range(view: &EditorTextView) -> std::ops::Range<usize> {
    let rect = view.visibleRect();
    let top = crate::highlight::line_at(view, rect.origin).unwrap_or(0);
    let low = rect.origin.y + rect.size.height - 1.0;
    // Scrolled to its end, the bottom of the screen shows the text container's inset below the last line.
    let bottom = crate::highlight::line_at(view, NSPoint::new(0.0, low))
        .or_else(|| {
            let seen = crate::viewport::seen(view);
            seen.within(rect.origin.y, low).map(|(place, _)| place.line).last()
        })
        .unwrap_or(top);
    top..bottom + 1
}

/// The editors of `workspace` with their tab ids, for the self-test.
pub fn editors_of(workspace: &(impl AsWorkspace + ?Sized)) -> Vec<(TabId, Retained<EditorTextView>)> {
    crate::editors_in(&crate::state(), &workspace.as_workspace())
        .into_iter()
        .filter_map(|v| Some((v.ivars().tab.get()?, v)))
        .collect()
}

/// What the bar above `view` says and offers while it shows, for the self-test.
pub fn conflict_bar(view: &EditorTextView) -> Option<(String, Vec<String>)> {
    conflict::inspect(view)
}

/// How far the last button of the bar above `view` ends before the bar's trailing edge, for the self-test.
pub fn conflict_buttons_gap(view: &EditorTextView) -> Option<f64> {
    conflict::buttons_gap(view)
}

/// The message, informative text and buttons with their keys of the question before the text of a gone file's editor
/// goes, for the self-test.
pub fn discard_question(view: &EditorTextView) -> (String, String, Vec<(String, String)>) {
    conflict::inspect_question(view)
}

/// Whether each git conflict place of `view` is open, with the UTF-16 offset it starts at, for the self-test (E345).
pub fn git_conflict_places(view: &EditorTextView) -> Option<Vec<(bool, usize)>> {
    conflict::git_places(view)
}

/// Clicks the button titled `title` of the bar above `view`, for the self-test; whether there was one.
pub fn press_conflict_button(view: &EditorTextView, title: &str) -> bool {
    conflict::press(view, title)
}

/// The text of the tab with the differences for `path`, for the self-test.
pub fn compared(path: &Path) -> Option<String> {
    compare::shown(path)
}

/// What one level of indentation of `view` is, for the self-test.
pub fn indent_unit(view: &EditorTextView) -> String {
    view.ivars().indent.borrow().clone()
}

/// The copy against a crash of `view`, for the self-test.
pub fn recovery_of(view: &EditorTextView) -> RecoveryId {
    view.ivars().file.recovery.clone()
}

/// The text view of the front editor of `workspace`, for the self-test.
pub fn editor_of(workspace: &(impl AsWorkspace + ?Sized), path: &Path) -> Option<Retained<EditorTextView>> {
    editor_for(workspace, path)
}

/// What the self-test does with folds and carets, through the code the commands run.
pub mod selftest {
    pub use crate::fold::{
        click as click_fold, fold_all, fold_at_cursor, folded, from_server, gutter, laid_out_lines, placeholders,
        toggle as toggle_fold, unfold_all,
    };
    pub use crate::multi::{add_next_occurrence, add_vertical, carets, column, copied, paste_text, set as set_carets};
}

/// What the self-test does with blame, through the code the commands run.
#[cfg(feature = "blame")]
pub mod blame_probe {
    pub use crate::blame::{dismiss, line, popover_texts, show_for_cursor};
    pub use crate::blame_column::of as column;
}

/// Types `text` as the keyboard would, through the view's input path.
pub fn type_text(view: &EditorTextView, text: &str) {
    use objc2_app_kit::NSTextInputClient;
    // SAFETY: The inserted object is an NSString, one of the two types this method accepts.
    unsafe {
        view.insertText_replacementRange(
            &ns(text),
            objc2_foundation::NSRange::new(objc2_foundation::NSNotFound.cast_unsigned(), 0),
        );
    }
}

/// Presses Return in `view`.
pub fn type_newline(view: &EditorTextView) {
    editing::newline(view);
}

/// Saves `view` and waits for the file to be written.
pub fn save_view(view: &EditorTextView) {
    save(view, false);
}

/// Whether a save of `view` still writes its file on the disk lane.
pub fn writing(view: &EditorTextView) -> bool {
    view.ivars().file.writes.borrow().is_writing()
}

pub use crate::changes::{
    Mark as ChangeMark, Seen as ChangesSeen, popover_buttons as change_buttons, popover_parts as change_popover,
    seen as changes_seen,
};
pub use crate::closing::{dirty_count, give_up_on, save_all, save_below_now};
pub use crate::file::update_dirty;
pub use crate::indent::{menu as indent_menu, shown as indent_shown};
pub use crate::opening::{toggle_wrap, wraps};
pub use crate::saving::{offer_next, run_until, save};
pub use crate::whitespace::visible as whitespace_visible;

/// Clicks the change mark of `line`, counted from 0, in `view`'s line number column, as the mouse would.
pub fn click_change(view: &EditorTextView, line: usize) -> bool {
    let Some(gutter) = view.ivars().around.gutter.borrow().as_ref().and_then(Weak::load) else {
        return false;
    };
    let Some(start) = view.line_start(line) else {
        return false;
    };
    let Some(row) = ide_ui_common::text_view::rect_of(view, start..start + 1) else {
        return false;
    };
    let row = gutter.convertRect_fromView(row, Some(view));
    let width = gutter.bounds().size.width;
    let at = NSRect::new(
        NSPoint::new(width - 8.0, row.origin.y),
        NSSize::new(8.0, row.size.height),
    );
    changes::clicked(view, line, &gutter, at)
}

/// Whether the first `fn` of `text` is shown in a keyword colour.
pub fn keyword_coloured(view: &EditorTextView, text: &str) -> bool {
    let Some(at) = text.find("fn ") else { return false };
    coloured_as(
        view,
        text[..at].encode_utf16().count(),
        splat_markdown::code::CodeToken::Keyword,
    )
}

/// Whether the character at UTF-16 offset `at` is shown in the colour of `token`.
pub fn coloured_as(view: &EditorTextView, at: usize, token: splat_markdown::code::CodeToken) -> bool {
    if view.storage().is_none_or(|storage| at >= storage.length()) {
        return false;
    }
    let expected: Retained<objc2::runtime::AnyObject> = style::token_color(token).into();
    crate::highlight::shown_color(view, at).is_some_and(|c| std::ptr::eq(&*c, &*expected))
}

/// The colour at UTF-16 offset `at` in sRGB as the view's appearance shows it, and whether the font there is bold.
pub fn styled_at(view: &EditorTextView, at: usize) -> Option<([f64; 3], bool)> {
    use objc2_app_kit::{NSAppearanceCustomization, NSColorSpace, NSFont, NSFontDescriptorSymbolicTraits};
    let storage = view.storage()?;
    let color = crate::highlight::shown_color(view, at)?;
    // SAFETY: The index lies inside the text, and a null pointer for the effective range, which the method allows.
    let font =
        unsafe { storage.attribute_atIndex_effectiveRange(constant!(NSFontAttributeName), at, std::ptr::null_mut()) }?;
    let color = color.downcast::<NSColor>().ok()?;
    let rgb = std::cell::Cell::new(None);
    view.effectiveAppearance()
        .performAsCurrentDrawingAppearance(&block2::RcBlock::new(|| {
            crate::util::guarded((), || {
                rgb.set(
                    color
                        .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
                        .map(|c| [c.redComponent(), c.greenComponent(), c.blueComponent()]),
                );
            })
        }));
    let bold = font
        .downcast::<NSFont>()
        .ok()?
        .fontDescriptor()
        .symbolicTraits()
        .contains(NSFontDescriptorSymbolicTraits::TraitBold);
    Some((rgb.get()?, bold))
}

/// Sends a mouse event of `kind` to the line number column of `view` beside `line`, counted from 0, `from_right`
/// points left of the column's right edge, as the mouse would; for the self-test. Gives the titles of the menu a right
/// click gets, and whether the mouse is over the column then.
pub fn gutter_mouse(
    view: &EditorTextView,
    line: usize,
    from_right: f64,
    kind: objc2_app_kit::NSEventType,
) -> Option<(Vec<String>, bool)> {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
    let gutter = view.ivars().around.gutter.borrow().as_ref().and_then(Weak::load)?;
    let start = view.line_start(line)?;
    let row = gutter.convertRect_fromView(ide_ui_common::text_view::rect_of(view, start..start + 1)?, Some(view));
    let at = NSPoint::new(
        gutter.bounds().size.width - from_right,
        row.origin.y + row.size.height / 2.0,
    );
    gutter.displayIfNeeded();
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        if kind == NSEventType::RightMouseDown { kind } else { NSEventType::LeftMouseDown },
        gutter.convertPoint_toView(at, None),
        NSEventModifierFlags::empty(),
        0.0,
        view.window()?.windowNumber(),
        None,
        0,
        1,
        0.0,
    )?;
    let mut titles = Vec::new();
    match kind {
        NSEventType::RightMouseDown => {
            let menu = gutter.menuForEvent(&event);
            titles.extend(
                menu.iter()
                    .flat_map(|m| m.itemArray().iter().map(|i| i.title().to_string()).collect::<Vec<_>>()),
            );
        }
        // SAFETY: The column's own handlers of these events, each given a mouse event in its window.
        NSEventType::MouseEntered => unsafe { objc2::msg_send![&*gutter, mouseEntered: &*event] },
        // SAFETY: `mouseExited:` of the column itself, given a mouse event of its own window.
        NSEventType::MouseExited => unsafe { objc2::msg_send![&*gutter, mouseExited: &*event] },
        // SAFETY: `mouseDown:` of the column itself, given a mouse event of its own window.
        _ => unsafe { objc2::msg_send![&*gutter, mouseDown: &*event] },
    }
    gutter.displayIfNeeded();
    Some((titles, gutter.hovered()))
}

/// Whether Tree-sitter has parsed the text of `view` once.
#[cfg(feature = "syntax")]
pub fn parsed(view: &EditorTextView) -> bool {
    view.ivars().parse.borrow().syntax.structure().is_some()
}
