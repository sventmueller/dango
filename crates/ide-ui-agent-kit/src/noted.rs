//! What a control was given for the default text size and does not tell again itself: the points of its symbol and the
//! control size its bezel is drawn for.

use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSControl, NSControlSize, NSView};
use objc2_foundation::NSNumber;

/// One byte per value a control carries for the default text size, whose addresses are the keys.
static KEYS: [u8; 2] = [0; 2];
const SYMBOL: usize = 0;
const BEZEL: usize = 1;

/// Notes that the symbol of `view` has `points` at the default text size.
pub(crate) fn note_symbol(view: &NSView, points: f64) {
    note(view, SYMBOL, &NSNumber::new_f64(points));
}

/// Notes that `control` has the control size `base` at the default text size.
pub(crate) fn note_bezel(control: &NSControl, base: NSControlSize) {
    note(control, BEZEL, &NSNumber::new_usize(base.0));
}

/// The points of `view`'s symbol at the default text size, if they were noted.
pub(crate) fn symbol(view: &NSView) -> Option<f64> {
    noted(view, SYMBOL).map(|points| points.as_f64())
}

/// The control size of `control` at the default text size, if it was noted.
pub(crate) fn bezel(control: &NSControl) -> Option<NSControlSize> {
    noted(control, BEZEL).map(|base| NSControlSize(base.as_usize()))
}

fn key(value: usize) -> *const c_void {
    (&raw const KEYS[value]).cast()
}

fn note(view: &NSView, value: usize, number: &NSNumber) {
    // SAFETY: `view` and `number` are Objective-C objects; the key is the address of a static, and the retaining
    // policy has the view keep the number and release one it replaces.
    unsafe {
        objc2::ffi::objc_setAssociatedObject(
            std::ptr::from_ref(view).cast_mut().cast::<AnyObject>(),
            key(value),
            std::ptr::from_ref(number).cast_mut().cast::<AnyObject>(),
            objc2::ffi::OBJC_ASSOCIATION_RETAIN_NONATOMIC,
        );
    }
}

fn noted(view: &NSView, value: usize) -> Option<Retained<NSNumber>> {
    // SAFETY: `view` is an Objective-C object and the key the address of a static, under which only `note` sets
    // values, always numbers.
    unsafe {
        let number = objc2::ffi::objc_getAssociatedObject(std::ptr::from_ref(view).cast::<AnyObject>(), key(value));
        Retained::retain(number.cast::<NSNumber>().cast_mut())
    }
}
