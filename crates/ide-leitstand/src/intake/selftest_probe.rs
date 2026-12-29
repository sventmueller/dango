//! The self-test's hooks of `intake.rs`: a round of reads now instead of after the interval, and what the self-test
//! reads of a folder's intake.

use super::*;

/// Reads the issues of every folder whose intake applies, as the next round would.
pub fn read_issues_now(leitstand: &Leitstand) {
    leitstand.poll_intake();
}

/// Whether intake from issues applies to `root`: its workflow file asks for it and the user confirmed it.
pub fn takes_issues(leitstand: &Leitstand, root: &Path) -> bool {
    leitstand
        .folders
        .intake_folders()
        .iter()
        .any(|(folder, _, _)| folder == root)
}

/// Whether a read of `root`'s issues, or of the issue of one of its orders, is on its way.
pub fn reading_issues(leitstand: &Leitstand, root: &Path) -> bool {
    let intake = leitstand.intake.borrow();
    let state = intake.folders.get(root);
    state.is_some_and(|state| state.reading || !state.checking.is_empty())
}

/// Whether a rate limit holds the reads of `root` back now.
pub fn issues_held(leitstand: &Leitstand, root: &Path) -> bool {
    let intake = leitstand.intake.borrow();
    let state = intake.folders.get(root);
    state.is_some_and(|state| ide_ci::now() < state.not_before)
}

/// The pages of the issues `root` took in as orders, as kept on this Mac.
pub fn issues_taken(leitstand: &Leitstand, root: &Path) -> BTreeSet<String> {
    leitstand
        .folders
        .borrow()
        .get(root)
        .and_then(|folder| crate::store::load_taken(&folder.project).ok())
        .unwrap_or_default()
}
