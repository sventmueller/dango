//! A window's pages at the interface size the user chose ([`crate::ui_size`]), such as the settings window's: the pages
//! are built at the default size, and [`follow`] keeps every view of a page at the chosen one from the moment it first meets it — text,
//! controls, the room between and around views, lists and the lengths of the layout — so a row a page builds anew
//! follows as well as the ones it was built with.

use dispatch2::MainThreadBound;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, MainThreadMarker, Message};
use objc2_app_kit::{
    NSControl, NSLayoutConstraint, NSScrollView, NSScroller, NSStackView, NSTableView, NSTextField, NSView,
    NSViewFrameDidChangeNotification,
};
use objc2_foundation::NSNumber;

use crate::interface_size::{self, follows};
use crate::ui_size::{self, Aspect};
use crate::util::{Observation, main_soon, observe};

/// One byte per value a view or constraint carries, whose addresses are the keys: that it follows already, and the
/// room after it in its stack, and the watch on what it builds later.
static KEYS: [u8; 3] = [0; 3];
const FOLLOWED: usize = 0;
const ROOM_AFTER: usize = 1;
const WATCHED: usize = 2;

/// Keeps `root` and every view below it at the interface size; what a view follows already, here or through
/// [`crate::ui_size`], stays as it is. A size that was scaled by hand must not be below `root`, it would grow twice.
pub fn follow(root: &NSView) {
    if first_time(root) {
        adopt(root);
    }
    let children: Vec<Retained<NSView>> = match root.downcast_ref::<NSScrollView>() {
        // A scroll view's own parts are AppKit's; only what it shows is a page's.
        Some(scroll) => scroll.documentView().into_iter().collect(),
        None => root.subviews().iter().collect(),
    };
    for child in &children {
        follow(child);
    }
}

/// Follows what a page builds after it was first followed: whenever `page` changes its size, as new rows make it.
pub fn watch(page: &NSView) -> Observation {
    page.setPostsFrameChangedNotifications(true);
    let mtm = MainThreadMarker::from(page);
    let weak = objc2::rc::Weak::new(page);
    observe(
        mtm,
        crate::constant!(NSViewFrameDidChangeNotification),
        Some(page),
        move |_| {
            let weak = MainThreadBound::new(weak.clone(), mtm);
            // Fonts and constraints change outside the layout pass that moved the page.
            main_soon(move || {
                if let Some(page) = MainThreadMarker::new().and_then(|mtm| weak.get(mtm).load()) {
                    follow(&page);
                }
            });
        },
    )
}

/// [`follow`] and [`watch`] for as long as `page` lives.
pub fn keep(page: &NSView) {
    follow(page);
    interface_size::hold(
        page,
        (&raw const KEYS[WATCHED]).cast(),
        watch(page),
        MainThreadMarker::from(page),
    );
}

/// The room `room`, drawn for the default size, after `view` in `stack`, at the interface size now and after a change.
pub fn set_room_after(stack: &NSStackView, room: f64, view: &NSView) {
    stack.setCustomSpacing_afterView(ui_size::scaled(room), view);
    associate(view, ROOM_AFTER, &NSNumber::new_f64(room));
}

fn adopt(view: &NSView) {
    if view.downcast_ref::<NSScroller>().is_some() {
        return;
    }
    if let Some(table) = view.downcast_ref::<NSTableView>() {
        adopt_table(table);
    } else if let Some(control) = view.downcast_ref::<NSControl>() {
        adopt_control(control);
    }
    if let Some(stack) = view.downcast_ref::<NSStackView>() {
        adopt_stack(stack);
    }
    for constraint in view.constraints().iter() {
        adopt_constraint(&constraint);
    }
}

fn adopt_control(control: &NSControl) {
    if !follows(control, Aspect::Font)
        && let Some(font) = control.font()
    {
        ui_size::set_font(control, &font);
    }
    if !follows(control, Aspect::ControlSize) {
        ui_size::follow_control_size(control, control.controlSize());
    }
    if let Some(field) = control.downcast_ref::<NSTextField>() {
        let width = field.preferredMaxLayoutWidth();
        if width > 0.0 && !follows(field, Aspect::Layout) {
            ui_size::keep(field, Aspect::Layout, move |field| {
                field.setPreferredMaxLayoutWidth(ui_size::scaled(width))
            });
        }
    }
}

fn adopt_stack(stack: &NSStackView) {
    let spacing = stack.spacing();
    // A spacing of a point or less joins neighbours' borders, which stay joined at any size.
    if spacing.abs() > 1.0 && !follows(stack, Aspect::Spacing) {
        ui_size::follow_spacing(stack, spacing);
    }
    if !follows(stack, Aspect::Insets) {
        ui_size::follow_insets(stack, stack.edgeInsets());
    }
    if follows(stack, Aspect::Layout) {
        return;
    }
    ui_size::keep(stack, Aspect::Layout, |stack| {
        for view in stack.arrangedSubviews().iter() {
            if let Some(room) = associated::<NSNumber>(&*view, ROOM_AFTER) {
                stack.setCustomSpacing_afterView(ui_size::scaled(room.doubleValue()), &view);
            }
        }
    });
}

fn adopt_table(table: &NSTableView) {
    if !follows(table, Aspect::Rows) {
        ui_size::follow_row_height(table);
    }
    if follows(table, Aspect::Layout) {
        return;
    }
    let widths: Vec<f64> = table.tableColumns().iter().map(|column| column.width()).collect();
    ui_size::keep(table, Aspect::Layout, move |table| {
        for (column, width) in table.tableColumns().iter().zip(&widths) {
            column.setWidth(ui_size::scaled(*width));
        }
        table.sizeLastColumnToFit();
    });
}

/// Follows `constraint` when the code laid it out with a length: AppKit's own constraints are of subclasses or carry
/// an identifier, and a hairline stays one.
fn adopt_constraint(constraint: &NSLayoutConstraint) {
    let length = constraint.constant();
    if length.abs() <= 1.0
        || constraint.class() != NSLayoutConstraint::class()
        || constraint.identifier().is_some()
        || follows(constraint, Aspect::Length)
        || !first_time(constraint)
    {
        return;
    }
    ui_size::follow_length(constraint, length);
}

/// Whether `object` has not been followed before; it counts as followed from now on.
fn first_time<T: Message>(object: &T) -> bool {
    if associated::<NSNumber>(object, FOLLOWED).is_some() {
        return false;
    }
    associate(object, FOLLOWED, &NSNumber::new_bool(true));
    true
}

fn associate<T: Message>(object: &T, key: usize, value: &NSNumber) {
    let object: *const T = object;
    // SAFETY: `object` and `value` are Objective-C objects; the key is the address of a static, and the retaining
    // policy has the object keep the value and release one it replaces.
    unsafe {
        objc2::ffi::objc_setAssociatedObject(
            object.cast_mut().cast::<AnyObject>(),
            (&raw const KEYS[key]).cast(),
            std::ptr::from_ref(value).cast_mut().cast::<AnyObject>(),
            objc2::ffi::OBJC_ASSOCIATION_RETAIN_NONATOMIC,
        );
    }
}

fn associated<V: Message>(object: &impl Message, key: usize) -> Option<Retained<V>> {
    let object: *const _ = object;
    // SAFETY: `object` is an Objective-C object and the key the address of a static; only `associate` sets values
    // under these keys, always of the type asked for here.
    unsafe {
        let value = objc2::ffi::objc_getAssociatedObject(object.cast::<AnyObject>(), (&raw const KEYS[key]).cast());
        Retained::retain(value.cast::<V>().cast_mut())
    }
}
