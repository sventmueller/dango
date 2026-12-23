//! Reading the constants the system's frameworks export.

/// Reads a constant that AppKit or Foundation exports.
#[macro_export]
macro_rules! constant {
    ($name:path) => {
        // SAFETY: the frameworks set their exported constants when they load, before any Rust code runs, and never
        // change them.
        unsafe { $name }
    };
}
