//! The app that is used in the trial.

use std::cell::{Cell, OnceCell};

use ide_ui_common::util::{guarded, ns};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSMenu, NSMenuItem,
    NSScrollView, NSSecureTextField, NSTableColumn, NSTableView, NSTableViewDataSource, NSTextField, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{NSInteger, NSObjectProtocol, NSPoint, NSRect, NSSize};

#[derive(Default)]
struct Ivars {
    fields: OnceCell<(Retained<NSTextField>, Retained<NSTextField>)>,
    pressed: Cell<usize>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Said` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETrialSaid"]
    #[ivars = Ivars]
    struct Said;

    unsafe impl NSObjectProtocol for Said {}

    impl Said {
        #[unsafe(method(ideTrialSay:))]
        fn say(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let Some((name, said)) = self.ivars().fields.get() else { return };
                let pressed = self.ivars().pressed.get() + 1;
                self.ivars().pressed.set(pressed);
                said.setStringValue(&ns(&format!("said: {} {pressed}", name.stringValue())));
            });
        }
    }

    unsafe impl NSTableViewDataSource for Said {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _table: &NSTableView) -> NSInteger {
            500
        }

        #[unsafe(method_id(tableView:objectValueForTableColumn:row:))]
        fn row(&self, _table: &NSTableView, _column: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<AnyObject>> {
            guarded(None, || Some(ns(&format!("Zeile {row}")).into_super().into()))
        }
    }
);

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

/// Without a menu item the field takes no `cmd+a`.
fn menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let (bar, edit) = (NSMenu::new(mtm), NSMenu::new(mtm));
    // SAFETY: Every responder may be asked for this action, which has no object of its own.
    let all = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &ns("Select All"),
            Some(sel!(selectAll:)),
            &ns("a"),
        )
    };
    edit.addItem(&all);
    for part in [&NSMenu::new(mtm), &edit] {
        let item = NSMenuItem::new(mtm);
        item.setSubmenu(Some(part));
        bar.addItem(&item);
    }
    bar
}

pub(crate) fn run() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.setMainMenu(Some(&menu(mtm)));
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let target: Retained<Said> = unsafe { msg_send![super(Said::alloc(mtm).set_ivars(Ivars::default())), init] };
    let content = NSView::new(mtm);
    let name = NSTextField::textFieldWithString(&ns(""), mtm);
    name.setFrame(rect(20.0, 250.0, 200.0, 24.0));
    name.setAccessibilityLabel(Some(&ns("Name")));
    let secret = NSSecureTextField::new(mtm);
    secret.setFrame(rect(20.0, 215.0, 200.0, 24.0));
    let said = ide_ui_common::util::label(mtm, "said:");
    said.setFrame(rect(130.0, 20.0, 250.0, 24.0));
    let button = ide_ui_common::build::button(mtm, "Sagen", &target, sel!(ideTrialSay:));
    button.setFrame(rect(20.0, 15.0, 80.0, 30.0));
    let table = NSTableView::new(mtm);
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("one"));
    column.setWidth(300.0);
    table.addTableColumn(&column);
    // SAFETY: The source is an object of this thread that the process keeps.
    unsafe { table.setDataSource(Some(ProtocolObject::from_ref(&*target))) };
    let scroll = NSScrollView::new(mtm);
    scroll.setFrame(rect(20.0, 60.0, 360.0, 140.0));
    scroll.setDocumentView(Some(&table));
    scroll.setHasVerticalScroller(true);
    let views: [&NSView; 5] = [&name, &secret, &said, &button, &scroll];
    for view in views {
        view.setTranslatesAutoresizingMaskIntoConstraints(true);
        content.addSubview(view);
    }
    let _ = target.ivars().fields.set((name, said));
    // SAFETY: A new window of this thread; it is kept until the process ends.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            rect(300.0, 300.0, 400.0, 290.0),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    window.setTitle(&ns("Probe"));
    window.setContentView(Some(&content));
    window.makeKeyAndOrderFront(None);
    app.run();
    drop(target);
}
