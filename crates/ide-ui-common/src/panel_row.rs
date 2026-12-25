//! The rows of a panel's list. AppKit draws a source list's selection as a material, which a theme's ground gives
//! nothing to blend with and which stays black in a window that was in the background as the theme changed; under a
//! theme the row draws the theme's selection itself.

use std::cell::{Cell, OnceCell};

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackgroundStyle, NSBezierPath, NSColor, NSImageView, NSTableCellView, NSTableRowView, NSTableView,
    NSTableViewSelectionHighlightStyle, NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSRect, NSSize};

use crate::util::{Observation, guarded, ns};
use crate::{paint, theme};

/// How far a selection keeps from the list's edges, and how round its corners are, as the source list draws it.
const INSET: f64 = 10.0;
const RADIUS: f64 = 5.0;

/// What a row keeps.
pub struct Ivars {
    /// Whether the selection stays grey while the list has the keyboard.
    quiet: bool,
    /// The style the list asked for, which holds without a theme.
    style: Cell<NSTableViewSelectionHighlightStyle>,
    watch: OnceCell<Observation>,
}

impl std::fmt::Debug for Ivars {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ivars")
            .field("quiet", &self.quiet)
            .finish_non_exhaustive()
    }
}

define_class!(
    // SAFETY: NSTableRowView has no subclassing requirements and `PanelRow` does not implement Drop.
    /// A row of a panel's list, whose selection has the theme's colour where there is one.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEPanelRowView"]
    #[ivars = Ivars]
    pub struct PanelRow;

    unsafe impl NSObjectProtocol for PanelRow {}

    impl PanelRow {
        /// The list sets its own style on every row it adds.
        #[unsafe(method(setSelectionHighlightStyle:))]
        fn set_selection_highlight_style(&self, style: NSTableViewSelectionHighlightStyle) {
            guarded((), || {
                self.ivars().style.set(style);
                self.apply_style();
            });
        }

        #[unsafe(method(setSelected:))]
        fn set_selected(&self, selected: bool) {
            // SAFETY: The superclass's own setter, with its signature.
            let _: () = unsafe { msg_send![super(self), setSelected: selected] };
            guarded((), || self.restyle());
        }

        #[unsafe(method(setEmphasized:))]
        fn set_emphasized(&self, emphasized: bool) {
            // SAFETY: The superclass's own setter, with its signature.
            let _: () = unsafe { msg_send![super(self), setEmphasized: emphasized && !self.ivars().quiet] };
            guarded((), || self.restyle());
        }

        #[unsafe(method(drawBackgroundInRect:))]
        fn draw_background(&self, dirty: NSRect) {
            // SAFETY: The superclass's own method, with its signature.
            let _: () = unsafe { msg_send![super(self), drawBackgroundInRect: dirty] };
            guarded((), || {
                if !self.isSelected() || !draws_itself() {
                    return;
                }
                let color = if self.isEmphasized() {
                    paint::selected()
                } else {
                    paint::selected_inactive()
                };
                color.setFill();
                let mut rect = self.bounds();
                rect.origin.x += INSET;
                rect.size = NSSize::new((rect.size.width - 2.0 * INSET).max(0.0), rect.size.height);
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, RADIUS, RADIUS).fill();
            });
        }
    }
);

/// Gives the symbols of `list`, a sidebar of pages, the theme's colours: the accent for the selected one and the muted
/// text's for the others; without a theme a source list has its own.
pub fn tint_symbols(list: &NSTableView) {
    let selected = list.selectedRow();
    for row in 0..list.numberOfRows() {
        let icon = list
            .viewAtColumn_row_makeIfNecessary(0, row, false)
            .and_then(|cell| cell.downcast::<NSTableCellView>().ok())
            // SAFETY: The cell keeps its image view, which is asked for on the main thread.
            .and_then(|cell| unsafe { cell.imageView() });
        let Some(icon) = icon else { continue };
        let colour = draws_itself().then(|| {
            if row == selected {
                paint::accent()
            } else {
                paint::text_muted()
            }
        });
        icon.setContentTintColor(colour.as_deref());
    }
}

fn draws_itself() -> bool {
    theme::current().is_some()
}

fn tinted_icons(view: &NSView, into: &mut Vec<(Retained<NSImageView>, Retained<NSColor>)>) {
    for child in &view.subviews() {
        if let Some(icon) = child.downcast_ref::<NSImageView>()
            && let Some(tint) = icon.contentTintColor()
        {
            into.push((objc2::Message::retain(icon), tint));
        }
        tinted_icons(&child, into);
    }
}

impl PanelRow {
    /// A row view for `list`: one it keeps for reuse, else a new one.
    pub fn kept(list: &NSTableView) -> Retained<NSTableRowView> {
        let identifier = ns("panel-row");
        // SAFETY: Without an owner no nib is loaded; the list only hands back a view it keeps for reuse.
        let kept = unsafe { list.makeViewWithIdentifier_owner(&identifier, None) }
            .and_then(|view| view.downcast::<NSTableRowView>().ok());
        kept.unwrap_or_else(|| {
            let row = Self::row(list.mtm(), false);
            row.setIdentifier(Some(&identifier));
            row
        })
    }

    /// A row whose selection stays grey whether or not the list has the keyboard.
    pub fn make_quiet(mtm: MainThreadMarker) -> Retained<NSTableRowView> {
        Self::row(mtm, true)
    }

    fn row(mtm: MainThreadMarker, quiet: bool) -> Retained<NSTableRowView> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            quiet,
            style: Cell::new(NSTableViewSelectionHighlightStyle::Regular),
            watch: OnceCell::new(),
        });
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let this: Retained<PanelRow> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let row = Weak::from_retained(&this);
        let watch = theme::on_change(mtm, move || {
            if let Some(row) = row.load() {
                row.apply_style();
                row.restyle();
            }
        });
        let _ = this.ivars().watch.set(watch);
        Retained::into_super(this)
    }

    fn apply_style(&self) {
        let style = if draws_itself() {
            NSTableViewSelectionHighlightStyle::None
        } else {
            self.ivars().style.get()
        };
        if self.selectionHighlightStyle() == style {
            return;
        }
        let mut icons = Vec::new();
        tinted_icons(self, &mut icons);
        // A source list's selection is a view of its own, which AppKit takes away only in the style that put it there.
        let selected = self.isSelected();
        if selected {
            // SAFETY: The superclass's own setter, with its signature.
            let _: () = unsafe { msg_send![super(self), setSelected: false] };
        }
        // SAFETY: The superclass's own setter, with its signature.
        let _: () = unsafe { msg_send![super(self), setSelectionHighlightStyle: style] };
        if selected {
            // SAFETY: As above.
            let _: () = unsafe { msg_send![super(self), setSelected: true] };
        }
        // Leaving the source list's style, AppKit takes the tint off every icon in the row.
        for (icon, tint) in icons {
            icon.setContentTintColor(Some(&tint));
        }
    }

    /// Draws anew. On `Emphasized` AppKit turns the text white, which a theme's pale selection does not carry, and a row
    /// without a selection style does not take its cells back to `Normal` itself.
    fn restyle(&self) {
        self.setNeedsDisplay(true);
        if !draws_itself() {
            return;
        }
        for view in self.subviews().iter() {
            if let Some(cell) = view.downcast_ref::<NSTableCellView>()
                && cell.backgroundStyle() != NSBackgroundStyle::Normal
            {
                cell.setBackgroundStyle(NSBackgroundStyle::Normal);
            }
        }
    }
}
