//! Making, renaming and deleting the files of a list. In the copy of a remote workspace this happens on the server, one
//! change after the other on the workspace's queue (E211); the copy follows from there, and the list follows the copy.
//! In a folder of this Mac it happens on the disk's queue, as a network volume may take long.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_core::lane::{DISK, Lane};
use ide_document::{New, Store};
use ide_project::files_panel::{Effect, Kind, Model};
use ide_ui_common::alert::{Alert, Role, first, warn};
use ide_ui_common::util::main_soon;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use splat_i18n::t;

use crate::view::FileTreeSource;

impl FileTreeSource {
    fn store(&self) -> Option<Arc<dyn Store>> {
        crate::host::disk_host().store(self.ivars().folder.root())
    }

    pub(crate) fn create_entry(&self, path: PathBuf, kind: Kind) {
        let target = path.clone();
        let Some(store) = self.store() else {
            self.on_lane(
                &DISK,
                move || crate::controller::create(&target, kind),
                move |result| Model::created(&path, kind, result),
            );
            return;
        };
        self.on_server(
            store,
            move |store| match kind {
                Kind::Folder => store.create(&target, New::Folder),
                Kind::File => store.create(&target, New::File(b"")),
            },
            move |result| Model::created(&path, kind, result),
        );
    }

    pub(crate) fn rename_entry(&self, from: PathBuf, to: PathBuf) {
        let Some(store) = self.store() else {
            let list = objc2::rc::Weak::from(self);
            let root = self.ivars().folder.root().to_path_buf();
            let moved = from.clone();
            let done = Box::new(move |result| {
                if let Some(list) = list.load() {
                    list.follow(Model::renamed(&moved, result));
                }
            });
            crate::host::disk_host().rename(&root, &from, &to, done);
            return;
        };
        let source = from.clone();
        self.on_server(
            store,
            move |store| store.rename(&source, &to),
            move |result| Model::renamed(&from, result),
        );
    }

    /// Deletes `paths` on the server once the user confirms; nothing there has a Trash to take them back from.
    pub(crate) fn delete_entries(&self, paths: Vec<PathBuf>) {
        let (question, detail) = Model::delete_question(&paths);
        let response = Alert::new(self.mtm(), &question)
            .warning()
            .informative(detail)
            .button(t("Löschen"), Role::Destructive)
            .button(t("Abbrechen"), Role::CancelOnEscape)
            .run_modal();
        if first(response) {
            self.delete_confirmed(paths);
        }
    }

    pub(crate) fn delete_confirmed(&self, paths: Vec<PathBuf>) {
        let Some(store) = self.store() else {
            return;
        };
        for path in paths {
            let target = path.clone();
            self.on_server(
                store.clone(),
                move |store| store.delete(&target),
                move |result| Model::deleted(&path, result),
            );
        }
    }

    /// Runs `work` on the queue of `store` and what `then` makes of its result back on the main thread.
    fn on_server(
        &self,
        store: Arc<dyn Store>,
        work: impl FnOnce(&dyn Store) -> io::Result<()> + Send + 'static,
        then: impl FnOnce(io::Result<()>) -> Option<Effect> + Send + 'static,
    ) {
        let worker = store.clone();
        self.on_lane(store.lane(), move || work(&*worker), then);
    }

    /// Runs `work` on `lane` and what `then` makes of its result back on the main thread.
    fn on_lane(
        &self,
        lane: &Lane,
        work: impl FnOnce() -> io::Result<()> + Send + 'static,
        then: impl FnOnce(io::Result<()>) -> Option<Effect> + Send + 'static,
    ) {
        let workspace = self.ivars().workspace;
        let then = Arc::new(Mutex::new(Some(then)));
        let answer = then.clone();
        let queued = lane.ask(work, move |result| {
            let result = result.unwrap_or_else(|| Err(ide_document::store::refused()));
            if let Some(then) = answer.lock_ignoring_poison().take() {
                main_soon(move || answered(workspace, then(result)));
            }
        });
        if queued.is_err()
            && let Some(then) = then.lock_ignoring_poison().take()
        {
            self.follow(then(Err(ide_document::store::refused())));
        }
    }

    fn follow(&self, effect: Option<Effect>) {
        if let Some(effect) = effect {
            self.run(effect);
        }
    }
}

/// Opens what a change made, or says why it failed; the list itself follows the folder.
fn answered(workspace: WorkspaceId, effect: Option<Effect>) {
    match effect {
        Some(Effect::Open(path)) => crate::host::open_host().open_file(workspace, &path, false),
        Some(Effect::Fail { message, detail }) => {
            if let Some(mtm) = MainThreadMarker::new() {
                warn(mtm, &message, &detail);
            }
        }
        _ => {}
    }
}
