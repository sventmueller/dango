//! The self-test's hooks of `login.rs`.

/// What the self-test would have opened or copied, in order.
pub(crate) fn opened() -> Vec<String> {
    crate::host::host().state().noted.borrow().clone()
}

/// Whether the self-test runs, which opens no browser and leaves the pasteboard alone, both the user's.
pub(super) fn under_selftest() -> bool {
    std::env::var_os("IDE_SELFTEST").is_some()
}

/// Keeps `text` for the self-test instead of opening or copying it.
pub(super) fn note(text: &str) {
    crate::host::host().state().noted.borrow_mut().push(text.to_string());
}
