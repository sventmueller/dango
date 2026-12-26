//! The sheet an export shows on its window while it runs: what it does, a spinning indicator and "Abbrechen"; when it
//! fails, the reason and "OK".

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSLayoutAttribute, NSProgressIndicator, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use ide_ui_common::build;
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::{guarded, ns};

pub(crate) struct SheetIvars {
    /// The export failed: the button only closes the sheet.
    failed: Cell<bool>,
    /// Hears that the button was pressed and whether the export failed.
    pressed: Box<dyn Fn(bool)>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `SheetTarget` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEExportSheetTarget"]
    #[ivars = SheetIvars]
    struct SheetTarget;

    unsafe impl NSObjectProtocol for SheetTarget {}

    impl SheetTarget {
        #[unsafe(method(ideExportSheetButton:))]
        fn button(&self, _sender: Option<&AnyObject>) {
            guarded((), || (self.ivars().pressed)(self.ivars().failed.get()));
        }
    }
);

/// The width at which the sheet's line of what runs wraps.
const LABEL_WIDTH: f64 = 320.0;

pub(crate) struct Sheet {
    parent: Retained<NSWindow>,
    panel: Retained<NSWindow>,
    label: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
    button: Retained<NSButton>,
    /// The button's target, which the button holds only weakly.
    target: Retained<SheetTarget>,
}

impl Sheet {
    /// Shows a sheet on `parent` saying `what` runs, whose button calls `pressed` with whether the export failed.
    pub(crate) fn show(parent: &NSWindow, what: &str, pressed: impl Fn(bool) + 'static) -> Sheet {
        let mtm = parent.mtm();
        let target = SheetTarget::alloc(mtm).set_ivars(SheetIvars {
            failed: Cell::new(false),
            pressed: Box::new(pressed),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let target: Retained<SheetTarget> = unsafe { msg_send![super(target), init] };
        let label = build::wrapping(mtm, what);
        label.setPreferredMaxLayoutWidth(LABEL_WIDTH);
        let spinner = build::progress_bar(mtm);
        build::spin(&spinner, true);
        let button = build::button(mtm, t("Abbrechen"), &target, sel!(ideExportSheetButton:));
        let stack = build::column(mtm, ide_ui_common::style::space::XXL, &[&label, &spinner, &button]);
        stack.setAlignment(NSLayoutAttribute::CenterX);
        stack.setEdgeInsets(build::even_insets(20.0));
        build::fixed_width(&spinner, 320.0);
        ide_ui_common::scale::follow(&stack);
        let panel = panel(mtm);
        panel.setContentView(Some(&stack));
        parent.beginSheet_completionHandler(&panel, None);
        Sheet {
            parent: parent.retain(),
            panel,
            label,
            spinner,
            button,
            target,
        }
    }

    pub(crate) fn close(&self) {
        self.parent.endSheet(&self.panel);
        self.panel.orderOut(None);
    }

    /// Says why the export failed; the sheet stays until the user closes it with OK.
    pub(crate) fn failed(&self, reason: &str) {
        self.target.ivars().failed.set(true);
        self.label.setStringValue(&ns(reason));
        build::spin(&self.spinner, false);
        self.spinner.setHidden(true);
        self.button.setTitle(&ns(t("OK")));
    }
}

fn panel(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(scaled(360.0), scaled(120.0)));
    // SAFETY: NSWindow's designated initializer on a newly allocated window.
    let panel = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel
}

#[cfg(feature = "selftest")]
mod selftest_probe;
