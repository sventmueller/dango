//! The helpers of `ide_ui_common::util`, with its constants of AppKit, and what every part of the editor shares that
//! knows no editor.

use std::path::Path;
use std::time::Duration;

pub(crate) use ide_ui_common::constant;
pub(crate) use ide_ui_common::util::*;

/// How long the main thread waits for a read, a frame at 120 Hz: an answer within it opens the tab at once, as
/// callers that use the editor right after opening expect.
pub(crate) const BUDGET: Duration = Duration::from_millis(8);

/// How long a read the full lane refused waits before it asks again, and how often it asks before it gives up.
pub(crate) const RETRY: Duration = Duration::from_millis(50);

/// The name of `path` as a tab and an alert show it.
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Runs `f` as the interval `name` on Instruments' Points of Interest track (SN-M1).
pub(crate) fn step(name: ide_core::signpost::Name, f: impl FnOnce()) {
    let _interval = ide_core::signpost::begin(name);
    f();
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn a_file_is_named_by_its_last_part_and_a_root_by_its_whole_path() {
        assert_eq!(super::display_name(Path::new("/Users/me/src/main.rs")), "main.rs");
        assert_eq!(super::display_name(Path::new("Makefile")), "Makefile");
        assert_eq!(super::display_name(Path::new("/")), "/");
        assert_eq!(super::display_name(Path::new("/tmp/..")), "/tmp/..");
    }
}
