//! What the header says of the project's working copy: the workspace list's word at once, the Mac's own answer once it
//! came, until the list has something newer.

use ide_companion::{GitSummary, GitView, Workspace};

#[derive(Debug, Default)]
pub(crate) struct Copy {
    summary: Option<GitSummary>,
    /// The working copy the Mac last answered with, which names the repository's own folder.
    view: Option<GitView>,
    /// That answer's line counts, until the workspace list brings newer ones.
    lines: Option<(u32, u32)>,
}

impl Copy {
    pub(crate) fn new(summary: Option<GitSummary>) -> Copy {
        Copy {
            summary,
            ..Copy::default()
        }
    }

    /// Takes the workspace list's word; whether it changed, so that the Mac is asked again.
    pub(crate) fn listed(&mut self, summary: Option<&GitSummary>) -> bool {
        if self.summary.as_ref() == summary {
            return false;
        }
        self.summary = summary.cloned();
        self.lines = None;
        true
    }

    pub(crate) fn answered(&mut self, view: GitView) {
        self.lines = balance(&view);
        self.view = Some(view);
    }

    /// The repository's folder, on another machine after its name, and the branch.
    pub(crate) fn location(&self, workspace: &Workspace) -> String {
        let listed = self.summary.as_ref().and_then(|git| git.branch.as_deref());
        let branch = self.view.as_ref().map_or(listed, |view| view.branch.as_deref());
        let path = (self.view.as_ref())
            .and_then(|view| view.repository.as_deref())
            .unwrap_or(&workspace.path);
        let place = match &workspace.remote {
            Some(host) if !path.is_empty() => format!("{host}: {path}"),
            _ => path.to_owned(),
        };
        match branch {
            Some(branch) if !place.is_empty() => format!("{place} · {branch}"),
            Some(branch) => branch.to_owned(),
            None => place,
        }
    }

    /// The lines added and removed, `None` where nobody counted them.
    pub(crate) fn lines(&self) -> Option<(u32, u32)> {
        self.lines.or_else(|| self.summary.as_ref()?.lines)
    }
}

/// The lines added and removed in the files `view` counted, `None` when it counted none.
fn balance(view: &GitView) -> Option<(u32, u32)> {
    let counted: Vec<_> = (view.files.iter())
        .filter(|f| f.added.is_some() || f.removed.is_some())
        .collect();
    if counted.is_empty() && !view.files.is_empty() {
        return None;
    }
    let added = counted.iter().filter_map(|f| f.added).sum();
    let removed = counted.iter().filter_map(|f| f.removed).sum();
    Some((added, removed))
}

#[cfg(test)]
mod tests {
    use ide_companion::{Demo, Detail, Source, Want};

    use super::*;

    fn view() -> GitView {
        let want = Want::Git {
            workspace: "app".into(),
        };
        match Demo.detail(&want) {
            Some(Detail::Git(view)) => view,
            other => panic!("the demo has no working copy: {other:?}"),
        }
    }

    #[test]
    fn the_macs_answer_shows_until_the_list_has_something_newer() {
        let summary = |lines| {
            Some(GitSummary {
                branch: Some("main".into()),
                lines: Some(lines),
                ..GitSummary::default()
            })
        };
        let mut copy = Copy::new(summary((1, 1)));
        assert_eq!(copy.lines(), Some((1, 1)));
        let mut answer = view();
        for file in &mut answer.files {
            (file.added, file.removed) = (Some(1), None);
        }
        let files = u32::try_from(answer.files.len()).unwrap();
        copy.answered(answer);
        assert_eq!(copy.lines(), Some((files, 0)));
        assert!(!copy.listed(summary((1, 1)).as_ref()));
        assert_eq!(copy.lines(), Some((files, 0)), "the same word says nothing newer");
        assert!(copy.listed(summary((5, 5)).as_ref()));
        assert_eq!(copy.lines(), Some((5, 5)));
    }

    #[test]
    fn files_nobody_counted_leave_the_balance_to_the_list() {
        let mut answer = view();
        for file in &mut answer.files {
            (file.added, file.removed) = (None, None);
        }
        assert_eq!(balance(&answer), None);
        answer.files.clear();
        assert_eq!(balance(&answer), Some((0, 0)), "a clean copy");
    }

    #[test]
    fn the_location_names_the_machine_the_folder_and_the_branch() {
        let mut workspace = Demo.workspaces().remove(0);
        (workspace.path, workspace.remote) = ("/opt/app".into(), Some("box".into()));
        let mut copy = Copy::new(None);
        assert_eq!(copy.location(&workspace), "box: /opt/app");
        let mut answer = view();
        (answer.repository, answer.branch) = (Some("/opt".into()), Some("main".into()));
        copy.answered(answer);
        assert_eq!(copy.location(&workspace), "box: /opt · main");
        (workspace.path, workspace.remote) = (String::new(), None);
        copy.view = None;
        copy.summary = Some(GitSummary {
            branch: Some("main".into()),
            ..GitSummary::default()
        });
        assert_eq!(copy.location(&workspace), "main");
    }
}
