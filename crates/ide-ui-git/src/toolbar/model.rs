//! When the toolbar's branch item shows, decided without AppKit.

use crate::model::Phase;

/// Whether the branch item hides in `phase`; `None` keeps what it shows while the panel reads again, as hiding it
/// would lay out the whole toolbar twice.
pub(crate) fn hidden(phase: &Phase) -> Option<bool> {
    match phase {
        Phase::Ready => Some(false),
        Phase::Loading => None,
        _ => Some(true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_branch_shows_once_the_repository_is_read_and_hides_where_git_does_not_run() {
        assert_eq!(hidden(&Phase::Ready), Some(false));
        for phase in [
            Phase::Untrusted,
            Phase::NoGit,
            Phase::NotRepository,
            Phase::WaitsForServer,
            Phase::Failed("broken".into()),
        ] {
            assert_eq!(hidden(&phase), Some(true), "{phase:?}");
        }
    }

    #[test]
    fn the_branch_keeps_what_it_shows_while_the_panel_reads_again() {
        assert_eq!(hidden(&Phase::Loading), None);
    }
}
