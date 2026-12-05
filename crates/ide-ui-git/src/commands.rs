//! The Git menu of the menu bar: every command of the stash also has a menu item, greyed out where it cannot run. The
//! items act on the Git panel of the workspace in front, a stash entry's on the one selected in its list.

use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSMenuItem;
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use super::model::Phase;
use super::model::RowKey;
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

        #[cfg(feature = "messages")]
        #[unsafe(method(ideGitMessage:))]
        fn message(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.front(GitPanel::generate_message));
        }

        #[cfg(feature = "messages")]
        #[unsafe(method(ideGitShowSent:))]
        fn show_sent(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.front(GitPanel::show_sent));
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            guarded(false, || {
                let Some(action) = item.action() else { return false };
                self.front_panel().is_some_and(|panel| panel.can(action, &panel.selected_keys()))
            })
        }
    }
);

/// The Git menu, between the app's own menus and Window.
pub fn menu(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    let commands = COMMANDS.with(|cell| {
        cell.get_or_init(|| {
            let this = GitCommands::alloc(mtm).set_ivars(std::rc::Rc::downgrade(&crate::host::state()));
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
    /// The Git panel of the workspace in front.
    fn front_panel(&self) -> Option<Retained<GitPanel>> {
        let shared = self.ivars().upgrade()?;
        let workspace = Workspace::frontmost()?;
        crate::host::host().panel_ready(workspace.id());
        shared.panels.of(workspace)
    }

    /// Opens the Git panel of the workspace in front, where the command's result appears, and runs `f` on it.
    fn front(&self, f: impl FnOnce(&GitPanel)) {
        let (Some(shared), Some(workspace)) = (self.ivars().upgrade(), Workspace::frontmost()) else {
            return;
        };
        crate::host::host().panel_ready(workspace.id());
        let Some(panel) = GitPanel::attach(&shared, &workspace) else {
            return;
        };
        crate::host::host().show_panel(workspace.id());
        f(&panel);
    }
}

impl GitPanel {
    /// Whether the command `action` can run now, a stash entry's on `keys`.
    pub(crate) fn can(&self, action: Sel, keys: &[RowKey]) -> bool {
        let state = self.read();
        let ready = state.phase == Phase::Ready && state.busy.is_none();
        let changed = !state.model.staged.is_empty() || !state.model.changes.is_empty();
        let staged = !state.model.staged.is_empty();
        let conflict = state.stash_apply.is_some();
        drop(state);
        if action == sel!(ideGitStash:) {
            ready && changed
        } else if action == sel!(ideGitStashStaged:) {
            ready && staged
        } else if [sel!(ideGitApplyStash:), sel!(ideGitPopStash:), sel!(ideGitDropStash:)].contains(&action) {
            ready && self.stashes().has_entry(self, keys)
        } else if action == sel!(ideGitFinishStash:) || action == sel!(ideGitAbortStash:) {
            ready && conflict
        } else {
            #[cfg(feature = "messages")]
            if let Some(can) = self.can_message(action, ready) {
                return can;
            }
            true
        }
    }
}
