//! The interface size itself, below everything that draws at it: the size the user chose, and [`keep`], which has a view
//! follow it.

use std::cell::Cell;
use std::ffi::c_void;

use ide_core::settings::{Key, Sharing};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_foundation::{NSNotificationCenter, NSObject, NSObjectProtocol, NSString};

use crate::observe::{Observation, observe};

/// The size the sizes in the code are drawn for, which shows them as they are.
pub const DEFAULT: f64 = 13.0;
/// The smallest size the settings offer.
pub const MIN: f64 = 10.0;
/// The largest size the settings offer; the native tab bar keeps its height, so a larger title would be cut.
pub const MAX: f64 = 18.0;

/// The size of the text of the sidebar and the tab bars, in points; their symbols, rows and room follow it.
pub const INTERFACE_FONT_SIZE: Key<f64> = Key::user("interfaceFontSize", Sharing::Shared, || DEFAULT);

/// The notification that tells the views made at the interface size that it changed.
const CHANGED: &str = "IDEInterfaceTextSizeChanged";

thread_local! {
    static SIZE: Cell<f64> = const { Cell::new(DEFAULT) };
}

/// The interface's text size; the default until the app sets the user's, as in unit tests.
pub fn current() -> f64 {
    SIZE.with(Cell::get)
}

/// `points`, a size drawn for text of [`DEFAULT`] size, at the interface size the user chose.
pub fn scaled(points: f64) -> f64 {
    points * current() / DEFAULT
}

/// Shows the interface at `size` points, as the settings have it; the app calls it as it starts.
pub fn set(size: f64) {
    let size = valid(size);
    if SIZE.with(|shown| shown.replace(size)) != size {
        // SAFETY: The app's own notification, posted without an object.
        unsafe {
            NSNotificationCenter::defaultCenter().postNotificationName_object(&NSString::from_str(CHANGED), None)
        };
    }
}

/// `size`, or the default where a hand-edited settings file holds something the interface cannot show.
fn valid(size: f64) -> f64 {
    if size.is_finite() {
        size.clamp(MIN, MAX)
    } else {
        DEFAULT
    }
}

/// What of a view follows the interface size; each owner keeps one follower per aspect, the last one set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aspect {
    Font,
    Symbol,
    Rows,
    Indent,
    Spacing,
    Insets,
    /// A length of a layout constraint.
    Length,
    /// The size AppKit draws a control's bezel at.
    ControlSize,
    /// Whatever else a view lays out at the interface size.
    Layout,
}

/// One byte per aspect, whose addresses key the followers a view holds.
static KEYS: [u8; 9] = [0; 9];

impl Aspect {
    fn key(self) -> *const c_void {
        let index = match self {
            Aspect::Font => 0,
            Aspect::Symbol => 1,
            Aspect::Rows => 2,
            Aspect::Indent => 3,
            Aspect::Spacing => 4,
            Aspect::Insets => 5,
            Aspect::Length => 6,
            Aspect::Layout => 7,
            Aspect::ControlSize => 8,
        };
        (&raw const KEYS[index]).cast()
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Follower` does not implement Drop; its observation ends
    // when the follower goes.
    /// The watch that keeps one aspect of a view at the interface size, held by the view so it ends with it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEInterfaceSizeFollower"]
    #[ivars = Observation]
    struct Follower;

    unsafe impl NSObjectProtocol for Follower {}
);

/// Runs `apply` on `owner` now and again at every change of the interface size while `owner` lives, in place of what
/// `owner` followed for `aspect` before.
pub fn keep<T: Message + 'static>(owner: &T, aspect: Aspect, apply: impl Fn(&T) + 'static) {
    keep_on(owner, aspect, CHANGED, apply);
}

/// [`keep`] for a text size of its own, whose changes the notification `changed` tells.
pub fn keep_on<T: Message + 'static>(owner: &T, aspect: Aspect, changed: &str, apply: impl Fn(&T) + 'static) {
    apply(owner);
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let weak = Weak::new(owner);
    let observation = observe(mtm, &NSString::from_str(changed), None, move |_| {
        if let Some(owner) = weak.load() {
            apply(&owner);
        }
    });
    hold(owner, aspect.key(), observation, mtm);
}

/// Whether `owner` follows a text size for `aspect` already.
pub fn follows<T: Message>(owner: &T, aspect: Aspect) -> bool {
    let object: *const T = owner;
    // SAFETY: `owner` is an Objective-C object and the key the address of a static; the value is only compared.
    let held = unsafe { objc2::ffi::objc_getAssociatedObject(object.cast::<AnyObject>(), aspect.key()) };
    !held.is_null()
}

/// Has `owner` keep `observation` under `key`, the address of a static, in place of the one it kept there before.
pub(crate) fn hold<T: Message>(owner: &T, key: *const c_void, observation: Observation, mtm: MainThreadMarker) {
    let follower = Follower::alloc(mtm).set_ivars(observation);
    // SAFETY: NSObject's designated initializer, on an allocation that `set_ivars` filled.
    let follower: Retained<Follower> = unsafe { msg_send![super(follower), init] };
    let object: *const T = owner;
    // SAFETY: `owner` is an Objective-C object and `follower` one too; the key is the address of a static, and the
    // retaining policy has the owner keep the follower and release one it replaces.
    unsafe {
        objc2::ffi::objc_setAssociatedObject(
            object.cast_mut().cast::<AnyObject>(),
            key,
            Retained::as_ptr(&follower).cast_mut().cast::<AnyObject>(),
            objc2::ffi::OBJC_ASSOCIATION_RETAIN_NONATOMIC,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_outside_the_settings_range_is_brought_into_it() {
        assert_eq!(valid(14.0), 14.0);
        assert_eq!(valid(2.0), MIN);
        assert_eq!(valid(400.0), MAX);
        assert_eq!(valid(f64::NAN), DEFAULT);
    }

    #[test]
    fn sizes_scale_by_the_share_of_the_default() {
        assert_eq!(scaled(22.0), 22.0, "the default shows the code's sizes");
        SIZE.with(|size| size.set(DEFAULT * 1.5));
        assert_eq!(scaled(22.0), 33.0);
        SIZE.with(|size| size.set(DEFAULT));
    }

    #[test]
    fn every_aspect_has_its_own_key() {
        let all = [
            Aspect::Font,
            Aspect::Symbol,
            Aspect::Rows,
            Aspect::Indent,
            Aspect::Spacing,
            Aspect::Insets,
            Aspect::Length,
            Aspect::Layout,
            Aspect::ControlSize,
        ];
        let keys: std::collections::HashSet<_> = all.iter().map(|aspect| aspect.key() as usize).collect();
        assert_eq!(keys.len(), all.len());
    }
}
