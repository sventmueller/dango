//! The oldest systems the apps run on and the processors the Mac app is built for.

/// The oldest macOS the Mac app runs on.
pub(crate) const MINIMUM_SYSTEM: &str = "14.0";

/// The oldest iOS the companion runs on.
pub(crate) const MINIMUM_IOS: &str = "18.0";

/// Each processor's target for cargo and its architecture for `lipo`.
pub(crate) const UNIVERSAL: [(&str, &str); 2] = [("aarch64-apple-darwin", "arm64"), ("x86_64-apple-darwin", "x86_64")];
