//! Looking for the servers of packages (E549): their extension finds or loads them on a thread of its own, which waits
//! for the user's rights there.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ide_core::main_thread::main_soon;
use ide_extension_host::Status;
use ide_extensions::ExtensionId;
use ide_lsp::{Cancel, Language, PackagedServer};
use splat_i18n::{t, tf};

use crate::engine;
use crate::held::servers::{Absent, Follower, Slot, State};
use crate::state::State as LspState;

/// Has the package of `server` get it ready for `slot` in the window of `folder`; `follower` hears of it.
pub(crate) fn find(state: &LspState, folder: &Path, slot: &Slot, server: &Arc<PackagedServer>, follower: &Follower) {
    let cancel = Cancel::new();
    *slot.state.borrow_mut() = State::Finding(cancel.clone());
    let packaged = &state.packaged;
    packaged.loading.borrow_mut().remove(&key(server));
    let Some(package) = packaged.catalog.borrow().package_of(server).cloned() else {
        *slot.state.borrow_mut() = State::Failed(t("Diese Erweiterung ist nicht mehr installiert.").to_owned());
        return;
    };
    let (at_work, server) = (packaged.engine.clone(), server.clone());
    let (folder, id) = (folder.to_path_buf(), slot.id);
    let (way, follower) = (state.way(), follower.clone());
    let started = ide_ui_common::util::spawn("lsp-extension", move || {
        let extension = package.manifest().id.clone();
        at_work.unanswered().remove(&extension);
        let extensions = engine::open(&at_work, &follower);
        let found = extensions.and_then(|extensions| {
            let config = engine::config(&extensions, &package, &server, &folder)?;
            Ok((extensions, config))
        });
        let (extensions, found) = match found {
            Ok((extensions, config)) => (Some(extensions), Ok(config)),
            Err(error) => {
                ide_core::diag::report("the server of an extension", format!("{}: {error}", server.server));
                (None, Err(Absent::Failed(engine::why_not(&at_work, &extension, &error))))
            }
        };
        if let Some(extensions) = &extensions {
            engine::tell_rights(&way, extensions, &extension);
        }
        let (place, theirs) = (folder.clone(), follower.clone());
        main_soon(move || {
            if !cancel.is_cancelled() {
                theirs.found(&place, id, found);
            }
        });
        let Some(extensions) = extensions else { return };
        match engine::extra(&extensions, &package, &server, &folder) {
            Ok(extra) => follower.taught(folder, server, extra),
            Err(error) => ide_core::diag::report("what an extension tells another server", error),
        }
    });
    if let Err(why) = started {
        *slot.state.borrow_mut() = State::Failed(why.0);
    }
}

/// `slot` ends while its server is still looked for: its extension stops what only this slot waited for.
pub(crate) fn give_up(state: &LspState, slot: &Slot) {
    let Language::Packaged(server) = &slot.language else {
        return;
    };
    let Some(extension) = ExtensionId::new(&server.extension) else {
        return;
    };
    let others: Vec<bool> = slots_of(state, &extension)
        .iter()
        .filter(|other| other.id != slot.id)
        .filter_map(|other| match &*other.state.borrow() {
            State::Finding(_) => Some(true),
            State::Running(_) => Some(false),
            _ => None,
        })
        .collect();
    if others.contains(&true) {
        return;
    }
    engine::tell(&state.packaged.engine, move |_, extensions| {
        if others.is_empty() {
            extensions.end(&extension);
        } else {
            extensions.dismiss(&extension);
        }
    });
}

/// The slots of every window whose server is from `extension`.
pub(crate) fn slots_of(state: &LspState, extension: &ExtensionId) -> Vec<Rc<Slot>> {
    let workspaces = state.lsp_workspaces.workspaces.borrow();
    let slots = workspaces.iter().flat_map(|workspace| workspace.slots.borrow().clone());
    slots
        .filter(|slot| is_from(&slot.language, extension.as_str()))
        .collect()
}

pub(crate) fn is_from(language: &Language, id: &str) -> bool {
    matches!(language, Language::Packaged(server) if server.extension == id)
}

fn key(server: &PackagedServer) -> (String, String) {
    (server.extension.clone(), server.server.clone())
}

/// What the status bar says while `server` is looked for.
pub(crate) fn looking(state: &LspState, server: &PackagedServer) -> String {
    let packaged = &state.packaged;
    if packaged.questions.borrow().is_open(&server.extension) {
        return tf("{} wartet auf deine Erlaubnis", &[&server.server]);
    }
    match packaged.loading.borrow().get(&key(server)) {
        Some(Status::Downloading) => tf("{} wird geladen …", &[&server.server]),
        Some(Status::Checking) => tf("{}: suche die neueste Version …", &[&server.server]),
        Some(Status::None | Status::Failed(_)) | None => tf("Suche Sprachserver für {} …", &[&server.language]),
    }
}
