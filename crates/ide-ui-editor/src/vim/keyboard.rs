//! Whether the keyboard layout in use types ASCII, which the system says of every input source: only on one that does
//! not, such as Russian, Greek or Hebrew, does Vim read a character as the key at its place on the US layout (E105).

use std::ptr::NonNull;

use objc2_core_foundation::{CFBoolean, CFRetained, CFString, CFType};

// SAFETY: The declarations match the Text Input Source Services functions and constant of Carbon's HIToolbox; the
// functions return a CFTypeRef or null, which `Option<NonNull<..>>` has the layout of.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn TISCopyCurrentKeyboardInputSource() -> Option<NonNull<CFType>>;
    fn TISGetInputSourceProperty(source: &CFType, key: &CFString) -> Option<NonNull<CFType>>;
    static kTISPropertyInputSourceIsASCIICapable: Option<&'static CFString>;
}

/// Whether the keyboard input source in use types ASCII, as German or US do; one the system cannot tell counts as one
/// that does, so that a typed character reaches Vim as it is.
pub(super) fn types_ascii() -> bool {
    // SAFETY: Takes nothing and returns an input source the caller owns, or null; called on the main thread, as the
    // Text Input Sources API asks, from the editor's handling of a key. `CFRetained` takes over the one reference and
    // releases it once.
    let source = unsafe { TISCopyCurrentKeyboardInputSource().map(|source| CFRetained::from_raw(source)) };
    // SAFETY: The framework sets its constant when it loads and never changes it.
    let key = unsafe { kTISPropertyInputSourceIsASCIICapable };
    let (Some(source), Some(key)) = (source, key) else {
        return true;
    };
    // SAFETY: `source` is a live input source and `key` one of its property names; the value returned belongs to
    // `source`.
    let value = unsafe { TISGetInputSourceProperty(&source, key) };
    // SAFETY: This property's value is a CFBoolean, read while `source` still holds it.
    value.is_none_or(|value| unsafe { value.cast::<CFBoolean>().as_ref() }.as_bool())
}
