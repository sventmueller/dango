//! The Git menu of the menu bar: every command of the stash and the history of a file also have a menu item, greyed
//! out where they cannot run. The items act on the Git panel of the workspace in front, a stash entry's on the one
//! selected in its list.

use std::cell::OnceCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSMenuItem;
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use super::file_history;
use super::model::{RowKey, State};
use super::panel::GitPanel;
use ide_ui_common::util::{guarded, item, separator, set_target, submenu};
use ide_ui_common::workspace_host::Workspace;

thread_local! {
    static COMMANDS: OnceCell<Retained<GitCommands>> = const { OnceCell::new() };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `GitCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEGitCommands"]
    #[ivars = std::rc::Weak<crate::State>]
    pub(crate) struct GitCommands;

    unsafe impl NSObjectProtocol for GitCommands {}

    impl GitCommands {
        #[unsafe(method(ideGitStash:))]
        fn stash(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.front(|panel| panel.stashes().ask(panel)));
        }

        #[unsafe(method(ideGitStashStaged:))]
        fn stash_staged(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.front(|panel| panel.stashes().stash_staged(panel)));
        }

        #[unsafe(method(ideGitApplyStash:))]
        fn apply(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.front(|panel| {
                    panel
                        .stashes()
                        .apply(panel, &panel.selected_keys(), ide_git::Unstash::Apply);
                });
            });
        }

        #[unsafe(method(ideGitPopStash:))]
        fn pop(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.front(|panel| {
                    panel
                        .stashes()
                        .apply(panel, &panel.selected_keys(), ide_git::Unstash::Pop);
                });
            });
        }

        #[unsafe(method(ideGitDropStash:))]
        fn drop_stash(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.front(|panel| panel.stashes().delete(panel, &panel.selected_keys())));
        }

        #[unsafe(method(ideGitFinishStash:))]
        fn finish(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.front(|panel| panel.stashes().finish_conflict(panel)));
        }

        #[unsafe(method(ideGitAbortStash:))]
        fn abort(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.front(|panel| panel.stashes().abort_conflict(panel)));
        }

        #[unsafe(method(ideGitFileHistory:))]
        fn file_history(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(panel) = self.front_panel()
                    && let Some(asked) = file_history::in_front(&panel)
                {
                    file_history::show(&panel, asked);
                }
            });
        }

        #[cfg(feature = "messages")]
        #[unsafe(method(ideGitMessage:))]
        fn message(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.front(|panel| panel.writer().generate(panel)));
        }

        #[cfg(feature = "messages")]
        #[unsafe(method(ideGitShowSent:))]
        fn show_sent(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.front(|panel| panel.writer().show_sent(panel)));
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            guarded(false, || {
                let Some(action) = item.action() else { return false };
                self.front_panel().is_some_and(|panel| {
                    if action == sel!(ideGitFileHistory:) {
                        file_history::in_front(&panel).is_some()
                    } else {
                        panel.can(action, &panel.selected_keys())
                    }
                })
            })
        }
    }
);

/// The Git menu of the panels of `state`, between the app's own menus and Window.
pub fn menu(state: &Rc<crate::State>, mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    let commands = COMMANDS.with(|cell| {
        cell.get_or_init(|| {
            let this = GitCommands::alloc(mtm).set_ivars(Rc::downgrade(state));
            // SAFETY: NSObject's initializer, called once on the newly allocated object.
            unsafe { msg_send![super(this), init] }
        })
        .clone()
    });
    let entries: Vec<(&str, Option<Sel>)> = vec![
        (t("Stash …"), Some(sel!(ideGitStash:))),
        (t("Nur Vorgemerktes stashen"), Some(sel!(ideGitStashStaged:))),
        ("", None),
        (t("Stash anwenden"), Some(sel!(ideGitApplyStash:))),
        (t("Stash anwenden und entfernen"), Some(sel!(ideGitPopStash:))),
        (t("Stash löschen …"), Some(sel!(ideGitDropStash:))),
        ("", None),
        (t("Stash-Konflikt abschließen"), Some(sel!(ideGitFinishStash:))),
        (t("Anwenden des Stashs abbrechen …"), Some(sel!(ideGitAbortStash:))),
        ("", None),
        (t("Verlauf der Datei"), Some(sel!(ideGitFileHistory:))),
    ];
    #[cfg(feature = "messages")]
    let entries = [
        entries,
        vec![
            ("", None),
            (t("Commit-Nachricht erzeugen"), Some(sel!(ideGitMessage:))),
            (t("Gesendeten Inhalt zeigen"), Some(sel!(ideGitShowSent:))),
        ],
    ]
    .concat();
    let items: Vec<Retained<NSMenuItem>> = entries
        .into_iter()
        .map(|(title, action)| match action {
            Some(action) => {
                let entry = item(mtm, title, Some(action), "");
                set_target(&entry, &commands);
                entry
            }
            None => separator(mtm),
        })
        .collect();
    submenu(mtm, "Git", items).0
}

impl GitCommands {
    fn front_panel(&self) -> Option<Retained<GitPanel>> {
        let app = self.ivars().upgrade()?;
        let workspace = Workspace::frontmost()?;
        crate::host::host().panel_ready(workspace.id());
        app.panels.of(workspace)
    }

    /// Opens the Git panel of the workspace in front, where the command's result appears, and runs `f` on it.
    fn front(&self, f: impl FnOnce(&GitPanel)) {
        let (Some(app), Some(workspace)) = (self.ivars().upgrade(), Workspace::frontmost()) else {
            return;
        };
        crate::host::host().panel_ready(workspace.id());
        let Some(panel) = GitPanel::attach(&app, &workspace) else {
            return;
        };
        crate::host::host().show_panel(workspace.id());
        f(&panel);
    }
}

impl GitPanel {
    /// Whether the command `action` can run now, a stash entry's on `keys`.
    pub(crate) fn can(&self, action: Sel, keys: &[RowKey]) -> bool {
        if action == sel!(ideGitFileHistory:) {
            return file_history::offered(self);
        }
        let entry = self.stashes().has_entry(self, keys);
        let stash = stash_can(&self.read(), action, entry);
        if let Some(can) = stash {
            return can;
        }
        if let [RowKey::Commit(hash)] = keys
            && crate::commit_actions::is_one(action)
        {
            let state = self.read();
            return state
                .model
                .commit(hash)
                .is_some_and(|commit| crate::commit_actions::can(&state, action, commit, state.model.in_head(hash)));
        }
        #[cfg(feature = "messages")]
        {
            let ready = self.read().is_free();
            if let Some(can) = self.writer().can(self, action, ready) {
                return can;
            }
        }
        true
    }
}

/// Whether the stash command `action` can run now, with an `entry` of the stash selected or not; `None` for another
/// command.
fn stash_can(state: &State, action: Sel, entry: bool) -> Option<bool> {
    let ready = state.is_free();
    let staged = !state.model.staged.is_empty();
    let changed = staged || !state.model.changes.is_empty();
    if action == sel!(ideGitStash:) {
        Some(ready && changed)
    } else if action == sel!(ideGitStashStaged:) {
        Some(ready && staged)
    } else if [sel!(ideGitApplyStash:), sel!(ideGitPopStash:), sel!(ideGitDropStash:)].contains(&action) {
        Some(ready && entry)
    } else if action == sel!(ideGitFinishStash:) || action == sel!(ideGitAbortStash:) {
        Some(ready && state.stash_apply.is_some())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use ide_git::{EntryKind, FileState, StatusEntry};

    use super::*;
    use crate::model::{FileRow, Mark, Phase, Task};

    fn row() -> FileRow {
        FileRow {
            entry: StatusEntry {
                path: "a.rs".into(),
                kind: EntryKind::Ordinary,
                index: FileState::Modified,
                worktree: FileState::Modified,
                submodule: None,
            },
            mark: Mark::Modified,
        }
    }

    fn ready() -> State {
        State {
            phase: Phase::Ready,
            ..State::default()
        }
    }

    #[test]
    fn stashing_needs_changes_and_stashing_only_the_staged_ones_something_staged() {
        let can = |state: &State| {
            [sel!(ideGitStash:), sel!(ideGitStashStaged:)].map(|action| stash_can(state, action, false))
        };
        assert_eq!(can(&ready()), [Some(false), Some(false)]);
        let mut changed = ready();
        changed.model.changes = vec![row()];
        assert_eq!(can(&changed), [Some(true), Some(false)]);
        let mut staged = ready();
        staged.model.staged = vec![row()];
        assert_eq!(can(&staged), [Some(true), Some(true)]);
        assert!(staged.begin(Task::Fetch, None));
        assert_eq!(can(&staged), [Some(false), Some(false)], "while something runs");
    }

    #[test]
    fn an_entrys_commands_need_one_selected_and_ending_an_apply_one_that_waits() {
        let entrys = [sel!(ideGitApplyStash:), sel!(ideGitPopStash:), sel!(ideGitDropStash:)];
        for action in entrys {
            assert_eq!(stash_can(&ready(), action, true), Some(true));
            assert_eq!(stash_can(&ready(), action, false), Some(false));
            assert_eq!(
                stash_can(&State::default(), action, true),
                Some(false),
                "before git is read"
            );
        }
        for action in [sel!(ideGitFinishStash:), sel!(ideGitAbortStash:)] {
            assert_eq!(stash_can(&ready(), action, true), Some(false));
        }
        assert_eq!(stash_can(&ready(), sel!(ideGitFetch:), true), None);
    }
}
