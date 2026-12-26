//! The self-test's hooks of `coverage.rs`.

use super::*;

impl TestsPanel {
    /// Takes `lcov`, an lcov tracefile with paths below the panel's folder, as the report of a run with coverage of
    /// `cargo test` that began now, for the self-test, which needs no tool that measures coverage.
    pub(crate) fn take_coverage_report(&self, lcov: &str) {
        let coverage = ide_test::coverage::lcov(lcov, self.root());
        let written = coverage
            .files()
            .keys()
            .filter_map(|path| Some((path.clone(), std::fs::metadata(path).ok()?.modified().ok()?)))
            .collect();
        let generation = {
            let mut flow = self.ivars().flow.borrow_mut();
            flow.coverage.start(std::time::SystemTime::now());
            flow.coverage.generation()
        };
        self.tell(Event::CoverageRead {
            generation,
            tool: Tool::Cargo,
            coverage: Ok(coverage),
            written,
        });
    }

    /// The rows of the coverage list as they read, each file and its share, while the list shows, for the self-test.
    pub(crate) fn coverage_rows(&self) -> Option<Vec<(String, String)>> {
        self.ivars().coverage.list.shown_rows()
    }

    /// Runs every test with coverage and shows what it finds, as the header's two buttons do, for the self-test.
    pub(crate) fn run_all_with_coverage(&self) {
        self.tell(Event::CoverageShown(true));
        self.tell(Event::RunCoverage);
    }
}
