//! The rows of a diff in two columns, whose sides stand on grounds of their own.

use std::cell::Cell;

use ide_git::LineKind;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBezierPath, NSTableRowView, NSTableView, NSUserInterfaceItemIdentification};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};

use super::cells::{TWO, background};
use ide_ui_common::paint;
use ide_ui_common::util::{guarded, ns};

/// The identifier the table keeps these row views under for reuse.
const ROW_ID: &str = "diff.sides";
/// How much of the text's colour the ground of a side without a line has.
const EMPTY_ALPHA: f64 = 0.05;
/// The width of the line between the sides.
const DIVIDER: f64 = 1.0;

/// The line on one side of a row: its kind and whether it moved; `None` for a side without one.
pub(crate) type Ground = Option<(LineKind, bool)>;

define_class!(
    // SAFETY: NSTableRowView has no subclassing requirements and `SideRowView` does not implement Drop.
    /// A row with the old state on the left and the new one on the right, each tinted as its line's kind.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEGitSideRowView"]
    #[ivars = Cell<[Ground; 2]>]
    pub(crate) struct SideRowView;

    unsafe impl NSObjectProtocol for SideRowView {}

    impl SideRowView {
        #[unsafe(method(drawBackgroundInRect:))]
        fn draw_background(&self, dirty: NSRect) {
            guarded((), || {
                // SAFETY: The superclass's own method, with its signature.
                let _: () = unsafe { msg_send![super(self), drawBackgroundInRect: dirty] };
                self.draw_sides();
            });
        }
    }
);

impl SideRowView {
    /// A row view for `table` with `sides`, the old one first: one the table keeps for reuse, else a new one.
    pub(crate) fn kept(table: &NSTableView, sides: [Ground; 2]) -> Retained<NSTableRowView> {
        let identifier = ns(ROW_ID);
        // SAFETY: Without an owner no nib is loaded; the table only hands back a view it keeps for reuse.
        let kept = unsafe { table.makeViewWithIdentifier_owner(&identifier, None) }
            .and_then(|view| view.downcast::<SideRowView>().ok());
        let row = kept.unwrap_or_else(|| {
            let new = SideRowView::alloc(table.mtm()).set_ivars(Cell::default());
            // SAFETY: NSView's designated initializer, called once on the newly allocated object.
            let row: Retained<SideRowView> = unsafe { msg_send![super(new), initWithFrame: NSRect::ZERO] };
            row.setIdentifier(Some(&identifier));
            row
        });
        row.ivars().set(sides);
        row.setNeedsDisplay(true);
        Retained::into_super(row)
    }

    fn draw_sides(&self) {
        let bounds = self.bounds();
        let middle = self.middle().unwrap_or(bounds.size.width / 2.0);
        let fill = |from: f64, to: f64| {
            NSBezierPath::fillRect(NSRect::new(
                NSPoint::new(from, bounds.origin.y),
                NSSize::new(to - from, bounds.size.height),
            ));
        };
        let [old, new] = self.ivars().get();
        for (side, from, to) in [(old, 0.0, middle), (new, middle, bounds.size.width)] {
            let color = match side {
                Some((kind, moved)) => background(kind, moved),
                None => Some(paint::text().colorWithAlphaComponent(EMPTY_ALPHA)),
            };
            if let Some(color) = color {
                color.setFill();
                fill(from, to);
            }
        }
        paint::border_faint().setFill();
        fill(middle, middle + DIVIDER);
    }

    /// Where the new side begins, halfway between the columns.
    fn middle(&self) -> Option<f64> {
        // SAFETY: A row view's superview is read on the main thread, where both live.
        let table = unsafe { self.superview() }?.downcast::<NSTableView>().ok()?;
        let (first, ..) = TWO[TWO.len() / 2];
        let column = table.columnWithIdentifier(&ns(first));
        (column >= 0).then(|| (table.rectOfColumn(column).origin.x - table.intercellSpacing().width / 2.0).round())
    }
}
