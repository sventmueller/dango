//! What the Git screen says and offers for a branch, and the commit the user writes, without UIKit.

use ide_companion::{Action, GitView};
use splat_i18n::{t, tf};

/// What `-open` asks the screen to open once the branch is read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Then {
    Commit,
    Push,
    Diff(String),
}

/// What `asked` opens of `view`: nothing where the screen would not offer it either.
pub(crate) fn then(asked: &str, view: &GitView) -> Option<Then> {
    match asked {
        "commit" => can_commit(view).then_some(Then::Commit),
        "push" => push(view).filter(|p| p.allowed).map(|_| Then::Push),
        file => Some(Then::Diff(file.to_owned())),
    }
}

/// The rows on the branch: its name, then its upstream and the distance to that.
pub(crate) fn branch(view: &GitView) -> Vec<(&'static str, String)> {
    let name = view.branch.as_deref().unwrap_or(t("Losgelöster HEAD"));
    let mut rows = vec![(t("Branch"), name.to_owned())];
    if let Some(upstream) = &view.upstream {
        rows.push((t("Upstream"), upstream.clone()));
        let distance = if view.ahead == 0 && view.behind == 0 {
            t("Auf dem Stand").to_owned()
        } else {
            tf(
                "{} voraus · {} zurück",
                &[&view.ahead.to_string(), &view.behind.to_string()],
            )
        };
        rows.push((t("Commits"), distance));
    }
    rows
}

/// Why neither commit nor push is offered, under the files.
pub(crate) fn note(view: &GitView) -> Option<&'static str> {
    (!view.trusted).then(|| t("Commit und Push gehen nur in einem Ordner, dem du vertraust."))
}

pub(crate) fn can_commit(view: &GitView) -> bool {
    view.trusted && !view.files.is_empty()
}

/// The push button and the question it asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Push {
    pub(crate) title: String,
    pub(crate) allowed: bool,
    pub(crate) question: String,
    pub(crate) message: String,
    /// The HEAD the user saw, which the Mac checks.
    head: String,
}

impl Push {
    pub(crate) fn action(&self, workspace: &str) -> Action {
        Action::Push {
            workspace: workspace.to_owned(),
            head: self.head.clone(),
        }
    }
}

/// The push `view` offers, none without commits to push or a place for them.
pub(crate) fn push(view: &GitView) -> Option<Push> {
    let upstream = view.upstream.as_deref().filter(|_| view.ahead > 0)?;
    let branch = view.branch.as_deref().unwrap_or("HEAD");
    let count = view.ahead.to_string();
    let (title, message) = if view.ahead == 1 {
        (
            t("1 Commit pushen").to_owned(),
            tf("1 Commit von „{}“ geht nach {}.", &[branch, upstream]),
        )
    } else {
        (
            tf("{} Commits pushen", &[&count]),
            tf("{} Commits von „{}“ gehen nach {}.", &[&count, branch, upstream]),
        )
    };
    Some(Push {
        title,
        allowed: view.trusted,
        question: tf("„{}“ pushen?", &[branch]),
        message,
        head: view.head.clone(),
    })
}

/// The commit of every change in `workspace` while its sheet is open.
#[derive(Debug)]
pub(crate) struct Commit {
    workspace: String,
    /// The HEAD the user saw, which the Mac checks.
    head: String,
    /// What is committed, such as „3 Änderungen auf main“.
    pub(crate) summary: String,
    sending: bool,
}

impl Commit {
    pub(crate) fn new(workspace: &str, view: &GitView) -> Commit {
        let summary = match (&view.branch, view.files.len()) {
            (Some(branch), 1) => tf("1 Änderung auf {}", &[branch]),
            (Some(branch), n) => tf("{} Änderungen auf {}", &[&n.to_string(), branch]),
            (None, 1) => t("1 Änderung").to_owned(),
            (None, n) => tf("{} Änderungen", &[&n.to_string()]),
        };
        Commit {
            workspace: workspace.to_owned(),
            head: view.head.clone(),
            summary,
            sending: false,
        }
    }

    pub(crate) fn sending(&self) -> bool {
        self.sending
    }

    /// Whether the button takes a tap with `typed` as the message.
    pub(crate) fn ready(&self, typed: &str) -> bool {
        !self.sending && !typed.trim().is_empty()
    }

    /// The command that commits with `typed` as the message, none while it is empty or another is on its way.
    pub(crate) fn send(&mut self, typed: &str) -> Option<Action> {
        if !self.ready(typed) {
            return None;
        }
        self.sending = true;
        Some(Action::Commit {
            workspace: self.workspace.clone(),
            message: typed.trim().to_owned(),
            head: self.head.clone(),
        })
    }

    /// The Mac refused, so the user may try again.
    pub(crate) fn refused(&mut self) {
        self.sending = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::{Change, FileChange};

    fn view(ahead: u32, files: usize) -> GitView {
        let file = FileChange {
            path: "a.rs".into(),
            change: Change::Modified,
            added: None,
            removed: None,
        };
        GitView {
            branch: Some("main".into()),
            head: "abc".into(),
            upstream: Some("origin/main".into()),
            ahead,
            files: vec![file; files],
            trusted: true,
            ..GitView::default()
        }
    }

    #[test]
    fn a_push_names_the_branch_and_the_head_the_user_saw() {
        assert_eq!(push(&view(0, 1)), None);
        let one = push(&view(1, 0)).expect("a commit waits");
        let two = push(&view(2, 0)).expect("commits wait");
        assert!(one.allowed && one.title != two.title);
        assert!(two.message.contains("main") && two.message.contains("origin/main"));
        assert!(matches!(two.action("w"), Action::Push { workspace, head } if workspace == "w" && head == "abc"));
        let nowhere = GitView {
            upstream: None,
            ..view(2, 0)
        };
        assert_eq!(push(&nowhere), None);
    }

    #[test]
    fn an_untrusted_folder_shows_its_changes_and_why_nothing_goes_out() {
        let seen = GitView {
            trusted: false,
            ..view(1, 1)
        };
        assert!(!can_commit(&seen) && note(&seen).is_some());
        assert!(push(&seen).is_some_and(|p| !p.allowed));
        assert_eq!((then("commit", &seen), then("push", &seen)), (None, None));
        assert_eq!(note(&view(1, 1)), None);
    }

    #[test]
    fn what_was_asked_for_opens_only_where_it_is_offered() {
        assert_eq!(then("commit", &view(0, 1)), Some(Then::Commit));
        assert_eq!(then("commit", &view(0, 0)), None);
        assert_eq!(then("push", &view(1, 0)), Some(Then::Push));
        assert_eq!(then("push", &view(0, 0)), None);
        assert_eq!(then("src/a.rs", &view(0, 0)), Some(Then::Diff("src/a.rs".into())));
    }

    #[test]
    fn the_branch_says_how_far_it_is_from_its_upstream() {
        let rows = branch(&view(2, 0));
        assert_eq!(rows.len(), 3);
        assert!(rows[2].1.contains('2'));
        assert_eq!(branch(&view(0, 0))[2].1, t("Auf dem Stand"));
        let detached = branch(&GitView::default());
        assert_eq!(detached, [(t("Branch"), t("Losgelöster HEAD").to_owned())]);
    }

    #[test]
    fn a_commit_goes_out_once_and_again_after_a_refusal() {
        let mut commit = Commit::new("w", &view(0, 2));
        assert!(commit.summary.contains('2') && commit.summary.contains("main"));
        assert_eq!(commit.send("  "), None);
        let sent = commit.send(" Fix it \n");
        assert!(matches!(&sent, Some(Action::Commit { message, head, .. }) if message == "Fix it" && head == "abc"));
        assert!(commit.sending() && !commit.ready("Fix it"));
        assert_eq!(commit.send("Fix it"), None);
        commit.refused();
        assert_eq!(commit.send("Fix it"), sent);
    }
}
