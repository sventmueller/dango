//! The device's protection of the files the app keeps.

use std::path::Path;

use objc2_foundation::{
    NSDictionary, NSFileManager, NSFileProtectionComplete, NSFileProtectionKey, NSNumber, NSString, NSURL,
    NSURLIsExcludedFromBackupKey,
};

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

/// Keeps `file` out of the backups of the iPhone, to iCloud and to a computer.
pub(crate) fn leave_out_of_backups(file: &Path) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
    let yes = NSNumber::new_bool(true);
    // SAFETY: the key is an immutable constant Foundation exports and takes a boolean number.
    let done = unsafe { url.setResourceValue_forKey_error(Some(&yes), NSURLIsExcludedFromBackupKey) };
    if let Err(error) = done {
        crate::diag::failed("keeping a file out of the backups", &error.localizedDescription());
    }
}
