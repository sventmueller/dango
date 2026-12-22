//! The popover of a change mark: the lines its hunk replaced, and the buttons that put them back, stage or unstage
//! the hunk (E365).

use dispatch2::MainThreadBound;
use ide_document::line_diff::{self, LineHunk};
use ide_document::{Anchor, Bias};
use objc2::Message;
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSButton, NSColor, NSFont, NSLineBreakMode, NSPopover, NSPopoverBehavior, NSScrollView, NSStackView, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSViewController,
};
use objc2_foundation::{NSEdgeInsets, NSPoint, NSRect, NSRectEdge, NSSize};
use splat_i18n::t;

use super::{Marked, Marks, Since, Stage, lines_of, marked_in};
use crate::util::{fixed_size, label, main_soon, ns, pin_inset, set_action};
use crate::view::EditorTextView;

/// The widest and tallest the replaced lines grow in the popover before they scroll.
const MAX_WIDTH: f64 = 560.0;
const MAX_HEIGHT: f64 = 260.0;
const PADDING: NSEdgeInsets = NSEdgeInsets {
    top: 10.0,
    left: 12.0,
    bottom: 10.0,
    right: 12.0,
};

/// The hunk a popover shows and what its buttons need.
pub(super) struct Shown {
    pub(super) marked: Marked,
    /// The lines the hunk replaced, in the commit or the index.
    pub(super) base_lines: String,
    /// The hunk's lines in the text, which a revert replaces and a stage takes; none for a staged hunk.
    pub(super) range: Option<(Anchor, Anchor)>,
    /// What staging or unstaging the hunk applies to the index, where git may run.
    pub(super) patch: Option<super::stage::Patch>,
}

/// The column was clicked on `line`, counted from 0, at `at` in `column`: shows the lines its hunk replaced, once the
/// marks caught up with the text where they lag behind it.
pub(crate) fn clicked(view: &EditorTextView, line: usize, column: &NSView, at: NSRect) -> bool {
    if current(view) {
        show_at(view, line, column, at)
    } else {
        catch_up(view, line, column, at)
    }
}

fn show_at(view: &EditorTextView, line: usize, column: &NSView, at: NSRect) -> bool {
    let shown = {
        let marks = view.ivars().marks.borrow();
        let now = view.document().revision();
        let Some((marked, hunk)) = marked_in(&marks, now, line) else {
            return false;
        };
        shown(view, &marks, marked, hunk)
    };
    let Some(shown) = shown else { return false };
    show(view, &shown, column, at);
    view.ivars().marks.borrow_mut().shown = Some(shown);
    true
}

/// Whether the marks were found in the text as it is now.
fn current(view: &EditorTextView) -> bool {
    let marks = view.ivars().marks.borrow();
    marks.revision == Some(view.document().revision())
        && marks.since.as_ref().is_some_and(|since| since.touched.is_empty())
}

/// Compares the text as it is now on the work lane, so that a click acts on what it sees, and shows the popover of
/// `line` once the answer is of the text still shown; false where the marks have nothing to compare with.
fn catch_up(view: &EditorTextView, line: usize, column: &NSView, at: NSRect) -> bool {
    let Some(base) = view.ivars().marks.borrow().base().cloned() else {
        return false;
    };
    let snapshot = view.document().snapshot();
    let mtm = view.mtm();
    let editor = MainThreadBound::new(Weak::from(view), mtm);
    let column = MainThreadBound::new(column.retain(), mtm);
    let queued = ide_core::lane::WORK.ask(
        move || super::compare::compare(&base, &snapshot, None),
        move |found| {
            main_soon(move || {
                let Some(mtm) = ide_core::main_thread::marker() else {
                    return;
                };
                if let (Some(view), Some(found)) = (editor.get(mtm).load(), found) {
                    caught_up(&view, found, line, column.get(mtm), at);
                }
            })
        },
    );
    queued.is_ok()
}

fn caught_up(view: &EditorTextView, found: super::compare::Found, line: usize, column: &NSView, at: NSRect) {
    let now = view.document().revision();
    if found.revision != now || view.window().is_none() {
        return;
    }
    {
        let mut marks = view.ivars().marks.borrow_mut();
        marks.hunks = found.hunks;
        marks.lines = found.lines;
        marks.revision = Some(now);
        marks.since = Some(Since::new(now));
    }
    show_at(view, line, column, at);
}

fn shown(view: &EditorTextView, marks: &Marks, marked: Marked, hunk: &LineHunk) -> Option<Shown> {
    let document = view.document();
    let text = document.text();
    let (base, range) = match marked.stage {
        Stage::Staged => (&marks.head.as_ref()?.text, None),
        Stage::Head | Stage::Unstaged => {
            let bytes = line_diff::line_bytes(text, hunk.new.clone());
            let start = text.byte_to_utf16(bytes.start).ok()?;
            let end = text.byte_to_utf16(bytes.end).ok()?;
            let anchors = (document.anchor(start, Bias::Left), document.anchor(end, Bias::Left));
            (marks.base()?, Some(anchors))
        }
    };
    let patch = match (marked.stage, &marks.index, &marks.head) {
        (Stage::Unstaged, Some(index), Some(head)) => super::stage::staging(text, hunk, head, index),
        (Stage::Staged, Some(index), Some(head)) => super::stage::Patch::of(&head.text, &index.text, hunk, head, index),
        _ => None,
    };
    Some(Shown {
        marked,
        base_lines: lines_of(base, &hunk.old),
        range,
        patch,
    })
}

fn show(view: &EditorTextView, shown: &Shown, column: &NSView, at: NSRect) {
    dismiss(view);
    let mtm = view.mtm();
    let content = content(mtm, view, shown);
    let size = content.fittingSize();
    let controller = NSViewController::new(mtm);
    controller.setView(&content);
    let popover = NSPopover::new(mtm);
    popover.setBehavior(NSPopoverBehavior::Transient);
    popover.setAnimates(false);
    popover.setContentViewController(Some(&controller));
    popover.setContentSize(size);
    popover.showRelativeToRect_ofView_preferredEdge(at, column, NSRectEdge::MaxX);
    view.ivars().marks.borrow_mut().popover = Some(popover);
}

/// What the popover holds: what happened, the lines it replaced and the buttons for the hunk, the main one last.
fn content(mtm: MainThreadMarker, view: &EditorTextView, shown: &Shown) -> Retained<NSView> {
    let title = label(mtm, shown.marked.description());
    title.setFont(Some(&NSFont::boldSystemFontOfSize(ide_ui_common::style::LABEL)));
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(objc2_app_kit::NSLayoutAttribute::Leading);
    stack.setSpacing(ide_ui_common::style::space::M);
    stack.addArrangedSubview(&title);
    if shown.marked.mark != super::Mark::Added {
        let caption = match shown.marked.stage {
            Stage::Unstaged => t("Vorgemerkter Stand"),
            Stage::Head | Stage::Staged => t("Stand im letzten Commit"),
        };
        stack.addArrangedSubview(&replaced_view(mtm, view, &shown.base_lines, caption));
    }
    let buttons = buttons(mtm, view, shown);
    if let [only] = buttons.as_slice() {
        stack.addArrangedSubview(only);
    } else {
        let row = NSStackView::new(mtm);
        row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        row.setSpacing(ide_ui_common::style::space::S);
        for button in &buttons {
            row.addArrangedSubview(button);
        }
        stack.addArrangedSubview(&row);
    }
    let container = NSView::new(mtm);
    container.addSubview(&stack);
    pin_inset(&stack, &container, PADDING);
    container
}

/// The buttons a hunk offers: revert alone against the commit; revert and stage, or unstage, against the index.
fn buttons(mtm: MainThreadMarker, view: &EditorTextView, shown: &Shown) -> Vec<Retained<NSButton>> {
    let button = |title: &str, tip: &str, action| {
        // SAFETY: A nil target until `set_action` below, which checks that the view answers the action.
        let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
        button.setToolTip(Some(&ns(tip)));
        set_action(&button, view, action);
        button
    };
    let revert = |tip| button(t("Zurücksetzen"), tip, sel!(ideRevertHunk:));
    match shown.marked.stage {
        Stage::Head => vec![revert(t(
            "Diesen Abschnitt auf den Stand des letzten Commits zurücksetzen",
        ))],
        Stage::Unstaged => {
            let mut buttons = vec![revert(t("Diesen Abschnitt auf den vorgemerkten Stand zurücksetzen"))];
            if shown.patch.is_some() {
                buttons.push(button(
                    t("Abschnitt vormerken"),
                    t("Die Änderungen dieses Abschnitts vormerken"),
                    sel!(ideStageHunk:),
                ));
            }
            buttons
        }
        Stage::Staged if shown.patch.is_some() => vec![button(
            t("Abschnitt zurücknehmen"),
            t("Die Vormerkung dieses Abschnitts zurücknehmen"),
            sel!(ideUnstageHunk:),
        )],
        Stage::Staged => Vec::new(),
    }
}

/// The replaced lines in the code font, scrolling when there are many.
fn replaced_view(mtm: MainThreadMarker, view: &EditorTextView, lines: &str, caption: &str) -> Retained<NSView> {
    let shown = lines.strip_suffix('\n').unwrap_or(lines);
    let shown = shown.strip_suffix('\r').unwrap_or(shown);
    let field = NSTextField::wrappingLabelWithString(&ns(shown), mtm);
    field.setFont(Some(&super::super::code_font(view.ivars().font_size.get() * 0.92)));
    field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    field.setLineBreakMode(NSLineBreakMode::ByClipping);
    field.setSelectable(true);
    crate::util::set_label(&field, Some(caption));
    let unbounded = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0e5, 1.0e5));
    let fitted = field.cell().map_or(NSSize::new(MAX_WIDTH, 40.0), |cell| {
        let size = cell.cellSizeForBounds(unbounded);
        NSSize::new(size.width.ceil(), size.height.ceil())
    });
    let size = NSSize::new(fitted.width.min(MAX_WIDTH).ceil(), fitted.height.min(MAX_HEIGHT).ceil());
    field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), fitted));
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), size));
    scroll.setHasVerticalScroller(fitted.height > MAX_HEIGHT);
    scroll.setHasHorizontalScroller(fitted.width > MAX_WIDTH);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&field));
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    fixed_size(&scroll, size.width, size.height);
    Retained::into_super(scroll)
}

/// Closes the popover of `view`, if one is shown.
pub(crate) fn dismiss(view: &EditorTextView) {
    let popover = view.ivars().marks.borrow_mut().popover.take();
    if let Some(popover) = popover {
        popover.close();
    }
}

/// `text` with every line break made `ending`, so that lines from a commit or the index with other breaks fit the
/// file.
pub(super) fn with_breaks(text: &str, ending: &str) -> String {
    text.split_inclusive('\n')
        .map(|line| match line.strip_suffix('\n') {
            Some(content) => format!("{}{ending}", content.strip_suffix('\r').unwrap_or(content)),
            None => line.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use ide_document::Text;

    use super::*;

    #[test]
    fn replaced_lines_take_the_breaks_of_the_file() {
        assert_eq!(with_breaks("b\r\nc\nd", "\r\n"), "b\r\nc\r\nd");
        assert_eq!(with_breaks("b\r\n", "\n"), "b\n");
        assert_eq!(lines_of(&Text::new("a\nb\nc"), &(1..3)), "b\nc");
    }
}
