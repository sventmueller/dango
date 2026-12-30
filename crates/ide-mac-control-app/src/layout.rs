//! Which key types a character on the keyboard layout in use, for shortcuts.

use std::ffi::c_void;
use std::sync::mpsc;
use std::time::Duration;

use ide_core::main_thread::main_soon;

/// How long the main thread may take.
const PATIENCE: Duration = Duration::from_secs(2);
const DOWN: u16 = 0;
const NO_DEAD_KEYS: u32 = 1;
const SHIFT: u32 = 0x02;

#[link(name = "Carbon", kind = "framework")]
// SAFETY: The functions of the text input sources with their C signatures from HIToolbox.
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *const c_void;
    fn TISGetInputSourceProperty(source: *const c_void, key: *const c_void) -> *const c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        max: usize,
        length: *mut usize,
        chars: *mut u16,
    ) -> i32;
    fn IsSecureEventInputEnabled() -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
// SAFETY: CoreFoundation's functions with their C signatures.
unsafe extern "C" {
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFRelease(object: *const c_void);
}

/// A key and whether shift is held for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stroke {
    pub(crate) code: u16,
    pub(crate) shift: bool,
}

/// Whether some app has the keyboard to itself, as one does while a password is typed.
pub(crate) fn is_secret() -> bool {
    // SAFETY: Asking for the state has no preconditions.
    unsafe { IsSecureEventInputEnabled() != 0 }
}

/// The key that types `letter`; none where the layout has none.
pub(crate) fn stroke(letter: char) -> Option<Stroke> {
    let (tell, told) = mpsc::channel();
    // HIToolbox answers for the layout on the main thread alone.
    main_soon(move || {
        let _ = tell.send(find(letter));
    });
    told.recv_timeout(PATIENCE).ok().flatten()
}

fn find(letter: char) -> Option<Stroke> {
    // SAFETY: The copied source is released below; the layout belongs to it and is only read while it lives.
    unsafe {
        let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
        if source.is_null() {
            return None;
        }
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let found = if data.is_null() {
            None
        } else {
            let (layout, keyboard) = (CFDataGetBytePtr(data).cast::<c_void>(), u32::from(LMGetKbdType()));
            let types = |shift: bool| (0..128u16).find(|code| typed(layout, keyboard, *code, shift) == Some(letter));
            [false, true]
                .into_iter()
                .find_map(|shift| types(shift).map(|code| Stroke { code, shift }))
        };
        CFRelease(source);
        found
    }
}

/// What the key `code` types.
///
/// # Safety
/// `layout` is a Unicode key layout that lives for the length of the call.
unsafe fn typed(layout: *const c_void, keyboard: u32, code: u16, shift: bool) -> Option<char> {
    let (mut dead, mut length, mut chars) = (0u32, 0usize, [0u16; 4]);
    // SAFETY: The caller vouches for the layout; the out-parameters are valid and as long as is said.
    let error = unsafe {
        UCKeyTranslate(
            layout,
            code,
            DOWN,
            if shift { SHIFT } else { 0 },
            keyboard,
            NO_DEAD_KEYS,
            &raw mut dead,
            chars.len(),
            &raw mut length,
            chars.as_mut_ptr(),
        )
    };
    let chars = chars.get(..length)?;
    let mut read = char::decode_utf16(chars.iter().copied());
    match (error, read.next(), read.next()) {
        (0, Some(Ok(one)), None) => Some(one),
        _ => None,
    }
}
