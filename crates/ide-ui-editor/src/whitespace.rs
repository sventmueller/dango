//! Whitespace made visible on request: spaces as faint dots, tabs as arrows and spaces and tabs at the end of a line
//! on a tinted ground. Drawn in a view over the text from TextKit 2's line geometry, so the text storage, its undo
//! and its colours stay untouched.

use std::cell::Cell;

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSBezierPath, NSColor, NSScrollView, NSTextLayoutFragment,
    NSTextLineFragment, NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use super::view::EditorTextView;
use crate::State;
use crate::followers::{Follower, Turn};
use crate::util::guarded;
use model::Mark;

mod model;

/// Whether editors show their whitespace, as the user last chose; read from the settings once.
#[derive(Default)]
pub(crate) struct Shown(Cell<Option<bool>>);

impl Shown {
    fn get(&self) -> bool {
        self.0.get().unwrap_or_else(|| {
            let value = crate::host::settings().show_whitespace;
            self.0.set(Some(value));
            value
        })
    }
}

/// Whether editors show their whitespace, as the user last chose.
pub(crate) fn shown(cx: &State) -> bool {
    cx.editor().whitespace.get()
}

/// Reads the setting again on next use, after it changed elsewhere, and redraws every editor of `cx`.
pub(crate) fn forget(cx: &State) {
    cx.editor().whitespace.0.set(None);
    for view in cx.editors().live() {
        redraw(&view);
    }
}

/// Shows whitespace in every editor, or hides it again, and remembers the choice.
pub(crate) fn toggle(cx: &State) {
    let shown = &cx.editor().whitespace;
    let value = !shown.get();
    shown.0.set(Some(value));
    crate::host::settings_host().set_show_whitespace(value);
    for view in cx.editors().live() {
        redraw(&view);
    }
}

pub(crate) struct OverlayIvars {
    editor: Weak<EditorTextView>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `Overlay` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEWhitespace"]
    #[ivars = OverlayIvars]
    pub(crate) struct Overlay;

    unsafe impl NSObjectProtocol for Overlay {}

    impl Overlay {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> {
            None
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            guarded((), || self.draw(dirty));
        }
    }
);

/// Lays the overlay over `editor`; `viewport` redraws it as the editor scrolls.
pub(crate) fn attach(editor: &EditorTextView, _scroll: &NSScrollView) {
    let this = Overlay::alloc(editor.mtm()).set_ivars(OverlayIvars {
        editor: Weak::from(editor),
    });
    // SAFETY: NSView's initializer, called once on the newly allocated object.
    let this: Retained<Overlay> = unsafe { msg_send![super(this), initWithFrame: editor.bounds()] };
    this.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    this.setAccessibilityElement(false);
    this.setHidden(!shown(editor.cx()));
    editor.addSubview_positioned_relativeTo(&this, NSWindowOrderingMode::Above, None);
    *editor.ivars().around.whitespace.borrow_mut() = Some(Weak::from(&*this));
}

/// Whether `item` is the menu item that shows whitespace, which then gets its check mark.
pub(crate) fn validate(cx: &State, item: &objc2_app_kit::NSMenuItem) -> Option<bool> {
    if item.action() != Some(objc2::sel!(ideToggleWhitespace:)) {
        return None;
    }
    item.setState(if shown(cx) {
        objc2_app_kit::NSControlStateValueOn
    } else {
        objc2_app_kit::NSControlStateValueOff
    });
    Some(true)
}

/// The marks of whitespace on screen are drawn again.
pub(crate) const MARKS: Follower =
    Follower::once(ide_core::signpost::name!("edit: whitespace"), Turn::Show, |view, _| {
        redraw(view)
    });

/// Draws the whitespace of `view`'s lines on screen again, or hides it.
pub(crate) fn redraw(view: &EditorTextView) {
    let Some(overlay) = view.ivars().around.whitespace.borrow().as_ref().and_then(Weak::load) else {
        return;
    };
    let show = shown(view.cx());
    overlay.setHidden(!show);
    if show {
        overlay.setNeedsDisplayInRect(view.visibleRect());
    }
}

/// Where a line fragment lies in the editor, and its text.
struct Line<'a> {
    fragment: &'a NSTextLineFragment,
    /// The fragment's top left corner in the editor.
    origin: NSPoint,
    height: f64,
    /// The text of the paragraph the fragment belongs to.
    paragraph: &'a NSString,
}

impl Line<'_> {
    fn x(&self, index: usize) -> f64 {
        let index = isize::try_from(index).unwrap_or(isize::MAX);
        self.origin.x + self.fragment.locationForCharacterAtIndex(index).x
    }
}

impl Overlay {
    fn draw(&self, dirty: NSRect) {
        let Some(editor) = self.ivars().editor.load() else {
            return;
        };
        let visible = editor.visibleRect();
        let top = visible.origin.y.max(dirty.origin.y);
        let bottom = (visible.origin.y + visible.size.height).min(dirty.origin.y + dirty.size.height);
        let seen = super::viewport::seen(&editor);
        for (place, fragment) in seen.within(top, bottom) {
            draw_fragment(fragment, place.rect.origin, top..bottom);
        }
    }
}

/// Draws the whitespace of one paragraph, whose layout fragment's top left corner is at `corner` in the editor, on
/// those of its lines that reach into the heights `shown`.
fn draw_fragment(fragment: &NSTextLayoutFragment, corner: NSPoint, shown: std::ops::Range<f64>) {
    let Some(lines) = super::insets::line_fragments(fragment) else {
        return;
    };
    let Some(first) = lines.firstObject() else { return };
    let paragraph = first.attributedString().string();
    let unit = |index: usize| paragraph.characterAtIndex(index);
    let end = model::text_end(paragraph.length(), unit);
    let trailing = model::trailing_start(end, unit);
    for fragment in &lines {
        let bounds = fragment.typographicBounds();
        let origin = NSPoint::new(corner.x + bounds.origin.x, corner.y + bounds.origin.y);
        if origin.y > shown.end {
            break;
        }
        if origin.y + bounds.size.height < shown.start {
            continue;
        }
        let line = Line {
            fragment: &fragment,
            origin,
            height: bounds.size.height,
            paragraph: &paragraph,
        };
        let range = fragment.characterRange();
        let span = range.location..(range.location + range.length).min(end);
        draw_line(&line, span, trailing);
    }
}

fn draw_line(line: &Line<'_>, span: std::ops::Range<usize>, trailing: usize) {
    if let Some(tinted) = model::trailing_part(&span, trailing) {
        let left = line.x(tinted.start);
        let right = line.x(span.end);
        NSColor::systemRedColor().colorWithAlphaComponent(0.16).setFill();
        objc2_app_kit::NSRectFill(NSRect::new(
            NSPoint::new(left, line.origin.y),
            NSSize::new(right - left, line.height),
        ));
    }
    NSColor::tertiaryLabelColor().set();
    let middle = line.origin.y + line.height / 2.0;
    let mut next_x = None;
    for index in span {
        let Some(mark) = model::mark(line.paragraph.characterAtIndex(index)) else {
            next_x = None;
            continue;
        };
        let left = next_x.unwrap_or_else(|| line.x(index));
        let right = line.x(index + 1);
        next_x = Some(right);
        if mark == Mark::Space {
            let size = 2.0;
            let dot = NSRect::new(
                NSPoint::new((left + right - size) / 2.0, middle - size / 2.0),
                NSSize::new(size, size),
            );
            NSBezierPath::bezierPathWithOvalInRect(dot).fill();
        } else if model::arrow_fits(left, right) {
            arrow(left + 2.0, right - 2.0, middle);
        }
    }
}

/// An arrow from `left` to `right` at height `y`.
fn arrow(left: f64, right: f64, y: f64) {
    let path = NSBezierPath::bezierPath();
    path.moveToPoint(NSPoint::new(left, y));
    path.lineToPoint(NSPoint::new(right, y));
    path.moveToPoint(NSPoint::new(right - 3.0, y - 3.0));
    path.lineToPoint(NSPoint::new(right, y));
    path.lineToPoint(NSPoint::new(right - 3.0, y + 3.0));
    path.setLineWidth(1.0);
    path.stroke();
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
