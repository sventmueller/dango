//! Entry points for the fuzz targets in `fuzz/`.

use std::path::Path;

use crate::coverage::{Coverage, go_profile, lcov};

/// Reads `bytes` as an lcov tracefile and as a Go profile; every file read must count lines, have an absolute path
/// and a share between 0 and 100.
pub fn coverage_reports(bytes: &[u8]) {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    let root = Path::new("/project");
    for report in [lcov(text, root), go_profile(text, root, Some("example.com/m"))] {
        check(&report);
    }
}

fn check(report: &Coverage) {
    for (path, lines) in report.files() {
        assert!(path.is_absolute(), "{}", path.display());
        let counted = lines.covered() + lines.uncovered();
        assert!(counted > 0, "a file without lines: {}", path.display());
        let percent = lines.percent().unwrap_or(-1.0);
        assert!((0.0..=100.0).contains(&percent), "{percent}");
    }
}
