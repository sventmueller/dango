//! The panel's branches: the popup that lists them, switching to one, and making a branch or a worktree.

use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, Message};
use objc2_app_kit::{NSControlStateValueOn, NSMenuItem};
use splat_i18n::{t, tf};

use super::model::Task;
use super::panel::GitPanel;
use super::text::Problem;
use super::{sheets, work};
use ide_ui_common::util::{item, ns, separator, set_target};

/// The tag of the menu item that asks for a new branch.
const NEW_BRANCH_TAG: isize = 1;
/// The tag of the menu item that asks for a new worktree.
const NEW_WORKTREE_TAG: isize = 2;

impl GitPanel {
    /// The branch popup: switches to the chosen branch, or asks for a new one.
    pub(crate) fn branch_chosen(&self, sender: Option<&AnyObject>) {
        let item = sender
            .and_then(|s| s.downcast_ref::<objc2_app_kit::NSPopUpButton>())
            .and_then(|popup| popup.selectedItem())
            .or_else(|| sender.and_then(|s| s.downcast_ref::<NSMenuItem>()).map(|i| i.retain()));
        let Some(item) = item else { return };
        if item.tag() == NEW_BRANCH_TAG {
            update_header(self);
            self.new_branch();
            return;
        }
        if item.tag() == NEW_WORKTREE_TAG {
            update_header(self);
            new_worktree(self);
            return;
        }
        let name = item
            .representedObject()
            .and_then(|o| o.downcast::<objc2_foundation::NSString>().ok())
            .map(|s| s.to_string());
        let current = self.read().branch.head.clone();
        match name {
            Some(name) if Some(&name) != current.as_ref() => switch_to(self, name),
            _ => update_header(self),
        }
    }

    pub(crate) fn new_branch(&self) {
        let Some(window) = self.controller().and_then(|c| c.window()) else {
            return;
        };
        let handle = self.handle();
        let info = t("Er beginnt beim aktuellen Commit, und Git wechselt gleich zu ihm.");
        sheets::branch_name(&window, t("Neuer Branch"), info, move |name| {
            handle.with(|panel| {
                let Some(repo) = panel.repo() else { return };
                if !panel.begin(Task::Switch, None) {
                    return;
                }
                let handle = panel.handle();
                work::long(
                    move || repo.switch_to_new_branch(&name, None),
                    move |result| handle.with(|panel| panel.remote().done(panel, result)),
                );
            });
        });
    }
}

fn switch_to(panel: &GitPanel, name: String) {
    let Some(repo) = panel.repo() else { return };
    if !panel.begin(Task::Switch, None) {
        update_header(panel);
        return;
    }
    let handle = panel.handle();
    work::long(
        move || repo.switch_branch(&name),
        move |result| {
            handle.with(|panel| {
                let refused = !matches!(result, Some(Ok(())));
                panel.remote().done(panel, result);
                // A refused switch leaves nothing for the refresh to redraw, so the popup would keep the branch picked.
                if refused {
                    update_header(panel);
                }
            })
        },
    );
}

/// Asks for a branch, makes a worktree for it beside the repository and opens that as a workspace of its own.
pub(crate) fn new_worktree(panel: &GitPanel) {
    let (Some(window), Some(repo)) = (panel.controller().and_then(|c| c.window()), panel.repo()) else {
        return;
    };
    let handle = panel.handle();
    let info = t("Er bekommt einen neuen Branch ab dem aktuellen Commit und öffnet sich als eigener Arbeitsbereich.");
    sheets::branch_name(&window, t("Neuer Worktree"), info, move |name| {
        handle.with(|panel| {
            if !panel.begin(Task::Worktree, None) {
                return;
            }
            let handle = panel.handle();
            work::long(
                move || {
                    let path = worktree_path(repo.root(), &name);
                    repo.add_worktree(&path, &name, None)
                        .map(|tree| tree.root().to_path_buf())
                },
                move |result| handle.with(|panel| worktree_added(panel, result)),
            );
        });
    });
}

fn worktree_added(panel: &GitPanel, result: Option<ide_git::Result<PathBuf>>) {
    panel.end();
    match result {
        Some(Ok(path)) => crate::host::host().open_workspace(&path),
        Some(Err(error)) => panel.report(&error),
        None => panel.set_problem(Some(Problem::plain(t("Git ist unerwartet abgebrochen.")))),
    }
    panel.start_refresh();
}

/// The branch popup with the branches the panel read; the distance to the upstream; which remote operations make
/// sense.
pub(crate) fn update_header(panel: &GitPanel) {
    let Some(ui) = panel.ui() else { return };
    let popup = &ui.branch;
    popup.removeAllItems();
    let Some(menu) = popup.menu() else { return };
    for item in branch_items(panel) {
        menu.addItem(&item);
    }
    menu.setAutoenablesItems(false);
    let state = panel.read();
    let current = state.branch.head.clone();
    let selected = current
        .as_deref()
        .and_then(|name| popup.itemArray().iter().find(|i| i.title().to_string() == name));
    match selected {
        Some(item) => popup.selectItem(Some(&item)),
        None => popup.selectItemAtIndex(0),
    }
    let detached = current.is_none();
    let ahead_behind = state.branch.ahead_behind;
    drop(state);
    ui.show_distance(ahead_behind);
    ui.pull.setEnabled(!detached);
    ui.push.setEnabled(!detached);
    panel.refresh_toolbar();
}

/// What the branch popup and the toolbar's pull-down offer: local branches, remote ones without a local branch,
/// "New Branch" and, where the app offers it, "New Worktree".
pub(crate) fn branch_items(panel: &GitPanel) -> Vec<Retained<NSMenuItem>> {
    let state = panel.read();
    let mtm = panel.mtm();
    let mut items = Vec::new();
    let current = state.branch.head.clone();
    if current.is_none() {
        let short = state.branch.commit.as_ref().map_or("", ide_git::CommitId::short);
        let detached = item(mtm, &tf("Losgelöst bei {}", &[short]), None, "");
        detached.setEnabled(false);
        items.push(detached);
    }
    let branches = state.branches.iter().map(|b| (b.name.as_str(), b.remote));
    let super::progress::BranchMenu { locals, remotes } = super::progress::branch_menu(branches, current.as_deref());
    for name in locals {
        items.push(branch_item(panel, name, name, current.as_deref()));
    }
    if !remotes.is_empty() {
        items.push(separator(mtm));
        let header = item(mtm, t("Remote-Branches"), None, "");
        header.setEnabled(false);
        items.push(header);
        for name in remotes {
            items.push(branch_item(panel, name, name, current.as_deref()));
        }
    }
    items.push(separator(mtm));
    let new = item(mtm, t("Neuer Branch …"), Some(objc2::sel!(ideGitBranch:)), "");
    new.setTag(NEW_BRANCH_TAG);
    set_target(&new, panel);
    items.push(new);
    if crate::host::style().new_worktrees {
        let tree = item(mtm, t("Neuer Worktree …"), Some(objc2::sel!(ideGitBranch:)), "");
        tree.setTag(NEW_WORKTREE_TAG);
        tree.setEnabled(state.branch.commit.is_some());
        set_target(&tree, panel);
        items.push(tree);
    }
    items
}

fn branch_item(panel: &GitPanel, title: &str, name: &str, current: Option<&str>) -> Retained<NSMenuItem> {
    let entry = item(panel.mtm(), title, Some(objc2::sel!(ideGitBranch:)), "");
    // SAFETY: A menu item can represent an object of any type.
    unsafe { entry.setRepresentedObject(Some(&ns(name))) };
    set_target(&entry, panel);
    if current == Some(name) {
        entry.setState(NSControlStateValueOn);
    }
    entry
}

/// A folder for the worktree of `branch` beside the repository at `root`: the repository's name and the branch's, with
/// a number added while the folder is taken.
pub(crate) fn worktree_path(root: &std::path::Path, branch: &str) -> PathBuf {
    ide_core::main_guard::blocking("looking for a free folder");
    let parent = root.parent().unwrap_or(root);
    let repo = root
        .file_name()
        .map_or_else(|| "repo".into(), |name| name.to_string_lossy().into_owned());
    let branch: String = branch
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '.' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let base = format!("{repo}-{}", branch.trim_matches(['-', '.']));
    (1..)
        .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
        .map(|name| parent.join(name))
        .find(|path| !path.exists())
        .unwrap_or_else(|| parent.join(base))
}

#[cfg(test)]
mod tests {
    use super::worktree_path;

    #[test]
    fn a_worktree_name_keeps_only_letters_digits_and_inner_marks() {
        let scratch = ide_core::testing::scratch("worktree-name");
        let root = scratch.path().join("app");
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(worktree_path(&root, "./fix me."), scratch.path().join("app-fix-me"));
        assert_eq!(worktree_path(&root, "v1.2_rc"), scratch.path().join("app-v1.2_rc"));
    }

    #[test]
    fn a_worktree_goes_beside_the_repository_under_both_names() {
        let scratch = ide_core::testing::scratch("worktree-path");
        let dir = scratch.path();
        let root = dir.join("app");
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(worktree_path(&root, "feature/login"), dir.join("app-feature-login"));
        std::fs::create_dir_all(dir.join("app-topic")).unwrap();
        assert_eq!(worktree_path(&root, "topic"), dir.join("app-topic-2"));
    }
}
