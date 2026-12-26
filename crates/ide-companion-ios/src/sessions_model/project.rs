//! The first section of a workspace's screen: its project's Git, CI and files.

use ide_companion::{CiEnd, GitSummary, Status, Workspace};
use splat_i18n::{t, tf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Git,
    /// The CI, with how its latest run stands.
    Ci(Status, CiEnd),
    Files,
}

impl Place {
    /// The name `-open <workspace>/<name>` opens it by.
    fn name(self) -> &'static str {
        match self {
            Place::Git => "git",
            Place::Ci(..) => "ci",
            Place::Files => "files",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) place: Place,
    pub(crate) title: &'static str,
    pub(crate) subtitle: Option<String>,
}

/// The rows of `workspace`'s project section: Git, CI when it has one, and its files.
pub(crate) fn rows(workspace: &Workspace) -> Vec<Row> {
    let git = Row {
        place: Place::Git,
        title: t("Git"),
        subtitle: workspace.git.as_ref().map(git_line),
    };
    let ci = workspace.ci.as_ref().map(|summary| Row {
        place: Place::Ci(summary.status, summary.end),
        title: t("CI"),
        subtitle: Some(summary.text.clone()).filter(|text| !text.is_empty()),
    });
    let files = Row {
        place: Place::Files,
        title: t("Dateien"),
        subtitle: None,
    };
    [Some(git), ci, Some(files)].into_iter().flatten().collect()
}

/// The place `-open` names as `name`, among `rows`.
pub(crate) fn named(rows: &[Row], name: &str) -> Option<Place> {
    rows.iter().map(|row| row.place).find(|place| place.name() == name)
}

/// What the Git row says about the branch: its name, the changes and the commits to push or pull.
fn git_line(git: &GitSummary) -> String {
    let mut parts = vec![git.branch.clone().unwrap_or_else(|| t("Losgelöster HEAD").to_owned())];
    parts.push(match git.changes {
        0 => t("Keine Änderungen").to_owned(),
        1 => t("1 Änderung").to_owned(),
        n => tf("{} Änderungen", &[&n.to_string()]),
    });
    if git.ahead > 0 {
        parts.push(format!("↑{}", git.ahead));
    }
    if git.behind > 0 {
        parts.push(format!("↓{}", git.behind));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use ide_companion::{Demo, Source};

    use super::*;

    #[test]
    fn a_project_without_ci_has_no_row_for_it() {
        let mut workspace = Demo.workspaces().remove(0);
        let all = rows(&workspace);
        assert_eq!(all.len(), 3);
        assert_eq!(named(&all, "ci"), Some(Place::Ci(Status::Running, CiEnd::Success)));
        workspace.ci = None;
        let without = rows(&workspace);
        assert_eq!(without.len(), 2);
        assert_eq!(
            (named(&without, "ci"), named(&without, "files")),
            (None, Some(Place::Files))
        );
    }

    #[test]
    fn the_git_row_names_the_branch_its_changes_and_what_to_push_or_pull() {
        let mut git = GitSummary {
            branch: Some("main".into()),
            ..GitSummary::default()
        };
        assert_eq!(git_line(&git), format!("main · {}", t("Keine Änderungen")));
        (git.changes, git.ahead, git.behind) = (3, 2, 1);
        assert_eq!(
            git_line(&git),
            format!("main · {} · ↑2 · ↓1", tf("{} Änderungen", &["3"]))
        );
        git.branch = None;
        assert!(git_line(&git).starts_with(t("Losgelöster HEAD")));
    }
}
