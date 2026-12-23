//! How git may treat a workspace's repository, where it runs for it, and what the panel and its diffs ask it for.

use std::path::Path;

use ide_git::{Policy, StatusOptions};
use ide_ui_common::workspace_host::{Trust, Workspace};

use crate::host::{host, style};
use crate::work::At;

/// What the panel and its diffs ask `git status` for. Git's own `status.showUntrackedFiles=no` is not followed, since
/// "Alle vormerken" stages untracked files all the same.
pub(crate) fn status_options() -> StatusOptions {
    StatusOptions {
        untracked: style().untracked,
        ignored: false,
    }
}

/// How git may treat the repository at `root` of `workspace`: neutralised unless the user trusts it; a closed
/// workspace counts as untrusted. In a remote workspace of an app that runs no git without trust, the user's yes to
/// running programs on the server is that trust (E209).
pub(crate) fn policy_of(workspace: &Workspace, root: &Path) -> Policy {
    if !style().runs_untrusted && host().place(root).is_remote() {
        return Policy::Trusted;
    }
    if workspace.load().is_some_and(|w| w.is_trusted()) {
        Policy::Trusted
    } else {
        Policy::Untrusted
    }
}

/// The way to the repository at `root` under `policy`, as the app places it now; on the main thread.
pub(crate) fn at(policy: Policy, root: &Path) -> At {
    At {
        policy,
        place: host().place(root),
    }
}
