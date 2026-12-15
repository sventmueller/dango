//! The self-test's hooks of `coverage.rs`.

use super::*;

impl TestsPanel {
    /// Takes `lcov`, an lcov tracefile with paths below the panel's folder, as the report of a run with coverage of
    /// `cargo test` that began now, for the self-test, which needs no tool that measures coverage.
    pub fn take_coverage_report(&self, lcov: &str) {
        let coverage = ide_test::coverage::lcov(lcov, self.root());
        let written = coverage
            .files()
            .keys()
            .filter_map(|path| Some((path.clone(), std::fs::metadata(path).ok()?.modified().ok()?)))
            .collect();
        self.ivars().coverage.shown.borrow_mut().start(SystemTime::now());
        self.coverage_read(Tool::Cargo, &coverage, written);
    }

    /// The rows of the coverage list as they read, each file and its share, while the list shows, for the self-test.
    pub fn coverage_rows(&self) -> Option<Vec<(String, String)>> {
        self.ivars().coverage.list.shown_rows()
    }
}
