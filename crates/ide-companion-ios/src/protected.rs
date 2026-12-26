//! The device's protection of the files the app keeps.

use std::path::Path;

use objc2_foundation::{NSDictionary, NSFileManager, NSFileProtectionComplete, NSFileProtectionKey, NSString};

/// Keeps `file` encrypted while the iPhone is locked, where the device protects files.
pub(crate) fn protect(file: &Path) {
    // SAFETY: both are immutable constants Foundation exports.
    let (key, complete) = unsafe { (NSFileProtectionKey, NSFileProtectionComplete) };
    let attributes = NSDictionary::from_slices(&[key], &[complete.as_ref()]);
    let path = NSString::from_str(&file.to_string_lossy());
    // SAFETY: the dictionary maps a file attribute key to a value of the type that key takes.
    if let Err(error) = unsafe { NSFileManager::defaultManager().setAttributes_ofItemAtPath_error(&attributes, &path) }
    {
        crate::diag::failed(
            "encrypting a file while the iPhone is locked",
            &error.localizedDescription(),
        );
    }
}
