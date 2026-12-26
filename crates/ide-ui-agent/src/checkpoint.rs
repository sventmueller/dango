//! Checkpoints of the folder around each turn (I6), which only Dango takes (feature `checkpoints`, phase 15 G5): one
//! before the prompt goes out, finished when the turn ends, restored from a user message's rewind menu. Without the
//! feature no checkpoint exists, and rewinding brings back the conversation only.

#[cfg(feature = "checkpoints")]
pub(crate) use ide_agent_host::checkpoints::{RestoreError, Store};

/// The app's git as the checkpoint store finds it.
#[cfg(feature = "checkpoints")]
struct HostGit;

#[cfg(feature = "checkpoints")]
impl ide_agent_host::checkpoints::GitSource for HostGit {
    fn git(&self) -> Option<ide_git::Git> {
        crate::host::host().git()
    }
}

#[cfg(feature = "checkpoints")]
pub(crate) mod review;
#[cfg(all(feature = "checkpoints", feature = "selftest"))]
pub(crate) mod selftest_probe;

use crate::tab::AgentTab;

/// The app's git, which a session takes its checkpoints with.
pub(crate) struct Git(#[cfg(feature = "checkpoints")] Option<ide_git::Git>);

impl Git {
    /// The app's git once the login shell's environment is known; waits for it, so worker threads only.
    pub(crate) fn find() -> Git {
        #[cfg(feature = "checkpoints")]
        return Git(crate::host::host().git());
        #[cfg(not(feature = "checkpoints"))]
        Git()
    }

    /// Has the session `launch` starts take its checkpoints with this git, on the server for a remote workspace's,
    /// where its files are (phase 16 stage 7a); on the main thread.
    pub(crate) fn hand_to(self, launch: &mut ide_session::Launch) {
        #[cfg(feature = "checkpoints")]
        {
            let server = crate::host::host().git_server(&launch.folder);
            launch.git = self.0.map(|git| match server {
                Some(server) => git.there(server),
                None => git,
            });
        }
        #[cfg(not(feature = "checkpoints"))]
        let _ = launch;
    }
}

/// The turn of `tab` ended: the checkpoint taken before it records the turn's end, unless the registry's driver does.
pub(crate) fn turn_ended(tab: &AgentTab) {
    let turn = tab.state.borrow_mut().turn_ended();
    #[cfg(feature = "checkpoints")]
    {
        let driver_records = tab.state.borrow().source().tab_session().is_some();
        if let Some(checkpoint) = turn.filter(|_| !driver_records)
            && let Some(state) = tab.agents()
        {
            let key = tab.key;
            let started = checkpoint.commit.clone();
            store_for(&state, tab.cwd()).finish(checkpoint, move |finished| {
                ide_ui_common::util::main_soon(move || {
                    if let Some(tab) = crate::tabs::get(key) {
                        tab.state.borrow_mut().checkpoint_finished(&started, &finished);
                        review::turn_finished(&tab, &finished);
                    }
                });
            });
        }
    }
    #[cfg(not(feature = "checkpoints"))]
    let _ = turn;
}

/// The checkpoints of `folder`, such as the one an agent tab works in, opened once per folder; on the server for a
/// remote workspace's.
#[cfg(feature = "checkpoints")]
pub(crate) fn store_for(state: &crate::State, folder: &std::path::Path) -> Store {
    let host = crate::host::host();
    let server = host.git_server(folder);
    let mut stores = state.checkpoints.borrow_mut();
    match stores.get(folder) {
        // A tab restored before its remote workspace came back opened the store as one of this Mac's.
        Some(store) if store.is_there() == server.is_some() => store.clone(),
        _ => {
            let store = Store::new(folder.to_path_buf(), &HostGit, server);
            stores.insert(folder.to_path_buf(), store.clone());
            store
        }
    }
}

#[cfg(feature = "checkpoints")]
mod restoring {
    use ide_git::{Restore, RestoreOptions};
    use ide_ui_common::alert::{Alert, Role};
    use ide_ui_common::util::main_soon;
    use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn};
    use splat_i18n::{t, tf};

    use super::{RestoreError, store_for};
    use crate::tab::AgentTab;

    /// Brings `checkpoint` back for `tab` with `options`, then tells how it went; once it is back, the conversation
    /// goes back to before the prompt `conversation`. False once the tab's agents are gone.
    pub(crate) fn restore(
        tab: &AgentTab,
        checkpoint: ide_git::Checkpoint,
        options: RestoreOptions,
        conversation: Option<u64>,
    ) -> bool {
        let Some(state) = tab.agents() else { return false };
        let key = tab.key;
        let again = checkpoint.clone();
        store_for(&state, tab.cwd()).restore(checkpoint, options, move |outcome| {
            main_soon(move || {
                let state = crate::host::state();
                if let Some(tab) = state.tab(key) {
                    restored(&tab, &state, again, conversation, outcome);
                }
            });
        });
        true
    }

    /// Tells how restoring `checkpoint` went and asks what to do with files the user changed since; `state` holds the
    /// answers the self-test gives.
    fn restored(
        tab: &AgentTab,
        state: &crate::State,
        checkpoint: ide_git::Checkpoint,
        conversation: Option<u64>,
        outcome: Result<Restore, RestoreError>,
    ) {
        let alert = match outcome {
            Ok(Restore::UserChanges(files)) => {
                let names: Vec<String> = files.iter().take(12).map(|f| f.display().to_string()).collect();
                let alert = Alert::new(
                    tab.mtm,
                    &tf(
                        "Du hast seitdem {} Dateien selbst geändert.",
                        &[&files.len().to_string()],
                    ),
                )
                .informative(&names.join("\n"))
                .button(t("Deine Änderungen behalten"), Role::Plain)
                .button(t("Trotzdem überschreiben"), Role::Plain)
                .button(t("Abbrechen"), Role::Plain);
                let response = crate::confirm::run_alert(state, alert);
                if response == NSAlertFirstButtonReturn {
                    let options = RestoreOptions {
                        keep: files,
                        ..RestoreOptions::default()
                    };
                    restore(tab, checkpoint, options, conversation);
                } else if response == NSAlertSecondButtonReturn {
                    let options = RestoreOptions {
                        force: true,
                        ..RestoreOptions::default()
                    };
                    restore(tab, checkpoint, options, conversation);
                }
                return;
            }
            Ok(Restore::Restored(done)) => {
                if let Some(controller) = tab.controller() {
                    crate::host::host().take_back_buffers(controller.id(), done.buffers.clone());
                }
                if let Some(id) = conversation {
                    crate::rewind::code_is_back(tab, id);
                }
                Alert::new(tab.mtm, t("Code zurückgespult"))
                    .informative(&rewound_text(done.written.len(), done.removed.len()))
            }
            Err(error) => Alert::new(tab.mtm, t("Zurückspulen fehlgeschlagen"))
                .informative(&ide_core::explain::Explain::explain(&error)),
        };
        crate::confirm::run_alert(state, alert);
    }

    /// What rewinding the code did, with `written` files brought back and `removed` ones deleted.
    pub(super) fn rewound_text(written: usize, removed: usize) -> String {
        let removed = removed.to_string();
        if written == 1 {
            tf("Eine Datei wiederhergestellt, {} entfernt.", &[&removed])
        } else {
            tf(
                "{} Dateien wiederhergestellt, {} entfernt.",
                &[&written.to_string(), &removed],
            )
        }
    }
}

#[cfg(feature = "checkpoints")]
pub(crate) use restoring::restore;

/// The checkpoints `tab` took before its prompts, newest first, for a view outside the tab such as the iPhone's (E250).
#[cfg(feature = "checkpoints")]
pub fn checkpoints_of(tab: &AgentTab) -> Vec<ide_git::Checkpoint> {
    let mut all: Vec<ide_git::Checkpoint> = tab.state.borrow().checkpoints().values().cloned().collect();
    all.sort_by_key(|c| std::cmp::Reverse(c.number));
    all
}

/// Runs `work` with the checkpoints of `tab`'s folder on a worker thread and hands its result to `done` there.
#[cfg(feature = "checkpoints")]
pub fn with_checkpoints<R: Send + 'static>(
    tab: &AgentTab,
    work: impl FnOnce(&ide_git::Checkpoints) -> ide_git::Result<R> + Send + 'static,
    done: impl FnOnce(Result<R, ide_core::explain::Explained>) + Send + 'static,
) {
    match tab.agents() {
        Some(state) => store_for(&state, tab.cwd()).read(work, done),
        None => done(Err(ide_core::explain::Explained(
            splat_i18n::t("Den Thread gibt es auf dem Mac nicht mehr.").to_owned(),
        ))),
    }
}

/// Brings `checkpoint` back for `tab` as its rewind does, handing the editors their buffers back, but refuses instead
/// of asking when the user changed files since; `done` gets the outcome on the main thread.
#[cfg(feature = "checkpoints")]
pub fn restore_checkpoint(
    tab: &AgentTab,
    checkpoint: ide_git::Checkpoint,
    done: impl FnOnce(Result<(), ide_core::explain::Explained>) + Send + 'static,
) {
    use ide_core::explain::Explained;
    use ide_git::Restore;
    let Some(state) = tab.agents() else {
        return done(Err(Explained(
            splat_i18n::t("Den Thread gibt es auf dem Mac nicht mehr.").to_owned(),
        )));
    };
    let workspace = tab.controller();
    store_for(&state, tab.cwd()).restore(checkpoint, Default::default(), move |outcome| {
        ide_ui_common::util::main_soon(move || {
            done(match outcome {
                Ok(Restore::UserChanges(files)) => Err(Explained(splat_i18n::tf(
                    "Du hast seitdem {} Dateien selbst geändert. Setze auf dem Mac zurück, um sie zu behalten oder zu überschreiben.",
                    &[&files.len().to_string()],
                ))),
                Ok(Restore::Restored(restored)) => {
                    if let Some(workspace) = workspace.and_then(|w| w.load()) {
                        crate::host::host().take_back_buffers(workspace.id(), restored.buffers);
                    }
                    Ok(())
                }
                Err(error) => Err(Explained::of(&error)),
            });
        });
    });
}

#[cfg(all(test, feature = "checkpoints"))]
mod tests {
    use super::restoring::rewound_text;

    #[test]
    fn one_restored_file_is_named_in_the_singular() {
        assert_eq!(rewound_text(1, 0), "Eine Datei wiederhergestellt, 0 entfernt.");
        assert_eq!(rewound_text(2, 1), "2 Dateien wiederhergestellt, 1 entfernt.");
        assert_eq!(rewound_text(0, 3), "0 Dateien wiederhergestellt, 3 entfernt.");
    }
}
