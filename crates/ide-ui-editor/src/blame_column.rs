//! The blame column (E86, "Blame zeigen"): before the line numbers, one entry per block of lines that one commit
//! changed last, author and age; a click opens the block's popover. Zero wide while hidden.

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSBezierPath, NSColor, NSEvent, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
    NSLayoutConstraint, NSLineBreakMode, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSScrollView,
    NSStringDrawing, NSView,
};
use objc2_foundation::{NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use splat_i18n::t;

use crate::blame::{self, Line};
use crate::style::beside_code;
use crate::util::{constant, guarded, ns};
use crate::view::EditorTextView;
use ide_ui_common::{ground, paint};

/// The column's width while it shows beside code of the default size.
pub(crate) const WIDTH: f64 = 190.0;
const INSET: f64 = 8.0;

pub(crate) struct ColumnIvars {
    editor: Weak<EditorTextView>,
    width: std::cell::RefCell<Option<Retained<NSLayoutConstraint>>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `BlameColumn` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEBlameColumn"]
    #[ivars = ColumnIvars]
    pub(crate) struct BlameColumn;

    unsafe impl NSObjectProtocol for BlameColumn {}

    impl BlameColumn {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, rect: NSRect) {
            guarded((), || self.draw(rect));
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            guarded((), || self.clicked(event));
        }
    }
);

/// One entry of the column: the block's first line, counted from 0, and its top and height in the column.
struct Entry {
    line: usize,
    top: f64,
    height: f64,
    text: String,
}

/// The blame column of `editor`, zero wide while hidden.
pub(crate) fn column(
    mtm: MainThreadMarker,
    scroll: &NSScrollView,
    editor: &EditorTextView,
) -> Option<Retained<NSView>> {
    let column = BlameColumn::new(mtm, scroll, editor);
    let width = column.widthAnchor().constraintEqualToConstant(0.0);
    width.setActive(true);
    column.set_width_constraint(width);
    Some(Retained::into_super(column))
}

impl BlameColumn {
    /// The column for `editor`, hidden; `viewport` redraws it as the editor scrolls.
    pub(crate) fn new(mtm: MainThreadMarker, _scroll: &NSScrollView, editor: &EditorTextView) -> Retained<BlameColumn> {
        let this = Self::alloc(mtm).set_ivars(ColumnIvars {
            editor: Weak::from(editor),
            width: std::cell::RefCell::new(None),
        });
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setClipsToBounds(true);
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(constant!(objc2_app_kit::NSAccessibilityGroupRole)));
        this.setAccessibilityLabel(Some(&ns(t("Blame"))));
        editor.ivars().around.blame.put(&this);
        this
    }

    /// Holds the column at `constraint`'s width, zero while hidden.
    pub(crate) fn set_width_constraint(&self, constraint: Retained<NSLayoutConstraint>) {
        *self.ivars().width.borrow_mut() = Some(constraint);
    }

    fn attributes(font_size: f64, color: &NSColor) -> Retained<NSDictionary<NSString, objc2::runtime::AnyObject>> {
        let style = NSMutableParagraphStyle::new();
        style.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        NSDictionary::<NSString, objc2::runtime::AnyObject>::from_retained_objects(
            &[
                constant!(NSFontAttributeName),
                constant!(NSForegroundColorAttributeName),
                constant!(NSParagraphStyleAttributeName),
            ],
            &[
                NSFont::systemFontOfSize(beside_code(NSFont::smallSystemFontSize(), font_size)).into(),
                objc2::Message::retain(color).into(),
                style.into_super().into(),
            ],
        )
    }

    /// The entries on screen: a block starts where a line's commit differs from the line before.
    fn entries(&self, editor: &EditorTextView) -> Vec<Entry> {
        let Some(lines) = blame::all_lines(editor) else {
            return Vec::new();
        };
        let visible = editor.visibleRect();
        let seen = crate::viewport::seen(editor);
        let mut entries: Vec<Entry> = Vec::new();
        for (place, _) in seen.within(visible.origin.y, visible.origin.y + visible.size.height) {
            let line = place.line;
            let here = lines.at(line);
            let starts = line == 0
                || entries.is_empty()
                || lines.at(line - 1) != here
                || crate::fold::hidden_by_fold(editor, editor.line_start(line.saturating_sub(1)).unwrap_or(0));
            if let Some(here) = here.filter(|_| starts) {
                let top = self
                    .convertPoint_fromView(NSPoint::new(0.0, place.rect.origin.y), Some(editor))
                    .y;
                entries.push(Entry {
                    line,
                    top,
                    height: place.rect.size.height,
                    text: entry_text(&here),
                });
            }
        }
        entries
    }

    fn draw(&self, rect: NSRect) {
        ground::document().setFill();
        objc2_app_kit::NSRectFill(rect);
        let Some(editor) = self.ivars().editor.load() else {
            return;
        };
        let width = self.bounds().size.width;
        paint::border().setFill();
        objc2_app_kit::NSRectFill(NSRect::new(
            NSPoint::new(width - 1.0, rect.origin.y),
            NSSize::new(1.0, rect.size.height),
        ));
        let font_size = editor.ivars().font_size.get();
        let normal = Self::attributes(font_size, &paint::text_muted());
        let uncommitted = Self::attributes(font_size, &paint::text());
        let entries = self.entries(&editor);
        for (index, entry) in entries.iter().enumerate() {
            if index > 0 {
                paint::border().setStroke();
                let path = NSBezierPath::bezierPath();
                path.moveToPoint(NSPoint::new(INSET, entry.top + 0.5));
                path.lineToPoint(NSPoint::new(width - INSET, entry.top + 0.5));
                path.setLineWidth(0.5);
                path.stroke();
            }
            let attributes = if entry.text == t("Nicht committet") {
                &uncommitted
            } else {
                &normal
            };
            let text = ns(&entry.text);
            let box_ = NSRect::new(
                NSPoint::new(INSET, entry.top + 1.0),
                NSSize::new(width - 2.0 * INSET, entry.height),
            );
            // SAFETY: The attributes hold a font, a colour and a paragraph style, as the method expects.
            unsafe { text.drawInRect_withAttributes(box_, Some(attributes)) };
        }
    }

    /// A click on an entry opens the popover of its block.
    fn clicked(&self, event: &NSEvent) {
        let Some(editor) = self.ivars().editor.load() else {
            return;
        };
        let y = self.convertPoint_fromView(event.locationInWindow(), None).y;
        let entries = self.entries(&editor);
        let hit = entries.iter().rev().find(|entry| entry.top <= y);
        if let Some(entry) = hit {
            let rect = NSRect::new(
                NSPoint::new(0.0, entry.top),
                NSSize::new(self.bounds().size.width, entry.height),
            );
            blame::show_popover(&editor, entry.line, self, rect);
        }
    }
}

/// An entry's text: the author and the age, or that the lines are not committed.
fn entry_text(line: &Line) -> String {
    match line {
        Line::Uncommitted => t("Nicht committet").to_string(),
        Line::Commit(commit) => splat_i18n::tf("{} · {}", &[&commit.author, &blame::age(commit.author_time)]),
    }
}

fn column_of(view: &EditorTextView) -> Option<Retained<BlameColumn>> {
    view.ivars().around.blame.find()
}

pub(crate) fn show(view: &EditorTextView, on: bool) {
    let Some(column) = column_of(view) else { return };
    if let Some(constraint) = column.ivars().width.borrow().as_ref() {
        let width = beside_code(WIDTH, view.ivars().font_size.get());
        constraint.setConstant(if on { width } else { 0.0 });
    }
    column.setAccessibilityElement(on);
    column.setNeedsDisplay(true);
}

/// Fits the column of `view`, if it shows, to the size of the code beside it.
pub(crate) fn fit(view: &EditorTextView) {
    if view.ivars().blame.borrow().column {
        show(view, true);
    }
}

/// Draws the column of `view` again, if it shows.
pub(crate) fn redraw(view: &EditorTextView) {
    view.ivars().around.blame.redraw_shown();
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

pub(crate) fn toggle_column(view: &EditorTextView) {
    let on = !view.ivars().blame.borrow().column && crate::blame::available(view);
    view.ivars().blame.borrow_mut().column = on;
    show(view, on);
}
