//! The self-test's hooks of `downloads.rs`.

use super::*;

impl Downloads {
    /// Saves into `Downloads` of the self-test's home, replacing a file of that name, since nobody is there to answer
    /// a save panel.
    pub(crate) fn save_without_asking(
        &self,
        download: &WKDownload,
        suggested: &str,
        handler: &RcBlock<dyn Fn(*mut NSURL)>,
    ) {
        let folder = ide_core::paths::home().join("Downloads");
        let _ = std::fs::create_dir_all(&folder);
        let file = NSURL::fileURLWithPath(&ns(&folder.join(suggested).to_string_lossy()));
        if !makes_room(download, &file) {
            handler.call((std::ptr::null_mut(),));
            return;
        }
        self.ivars()
            .running
            .borrow_mut()
            .push((objc2::Message::retain(download), file.clone()));
        handler.call((Retained::as_ptr(&file).cast_mut(),));
    }
}
