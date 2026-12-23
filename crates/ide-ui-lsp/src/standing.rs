//! What the status bar says about a language server, and the action it offers.

use std::path::Path;

use ide_lsp::{NotFound, Status};
use splat_i18n::{t, tf};

use crate::editor::Editor;
use crate::held::servers::{Slot, State};
use crate::held::status;
use crate::languages::language_of;
use crate::servers::{serves, slot};
use crate::state::State as LspState;

/// What the status bar of `view` says about its server, and the action its button offers.
pub(crate) fn server_status(state: &LspState, view: &dyn Editor) -> (String, status::Action) {
    let Some(path) = view.document().path().map(Path::to_path_buf) else {
        return (String::new(), status::Action::None);
    };
    if language_of(&path).is_none() {
        return (String::new(), status::Action::None);
    }
    let root = view.project_root();
    if let Some(slot) = root.as_deref().and_then(|root| shown_slot(state, view, root)) {
        return slot_status(&slot);
    }
    let text = match root {
        None => t("Sprachserver nur in einem Ordner"),
        Some(root) if !serves(&root) => t("Sprachserver aus: Ordner nicht vertraut"),
        Some(_) => "",
    };
    (text.to_string(), status::Action::None)
}

/// The second servers the user declined to install, by name, which the status bar no longer offers.
pub(crate) const DECLINED: ide_core::settings::Key<Vec<String>> =
    ide_core::settings::Key::user("companionsDeclined", ide_core::settings::Sharing::PerMac, Vec::new);

/// The slot whose state the status bar of `view` shows: the main one while it is missing, installing or failed, else a
/// second server that wants attention, such as one missing, installing, failed or with a notice, else the main one
/// (E140).
pub(crate) fn shown_slot(state: &LspState, view: &dyn Editor, root: &Path) -> Option<std::rc::Rc<Slot>> {
    let (main, companions) = {
        let view_state = view.lsp().borrow();
        (
            view_state.slot,
            view_state.companions.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        )
    };
    let main = main.and_then(|id| slot(state, root, id));
    let main_wants = main.as_ref().is_some_and(|main| {
        matches!(
            &*main.state.borrow(),
            State::Missing(_) | State::Installing(..) | State::Failed(_)
        )
    });
    if main_wants {
        return main;
    }
    let declined = ide_core::settings::Settings::load_user().get(&DECLINED);
    let wanting = companions
        .into_iter()
        .filter_map(|id| slot(state, root, id))
        .find(|companion| {
            let notice = companion.message.borrow().is_some();
            match &*companion.state.borrow() {
                State::Missing(_) => !declined.iter().any(|name| name == companion.language.name()),
                State::Installing(..) | State::Failed(_) => true,
                State::Running(_) => notice,
                State::Finding(_) => false,
            }
        });
    wanting.or(main)
}

pub(crate) fn slot_status(slot: &Slot) -> (String, status::Action) {
    match &*slot.state.borrow() {
        State::Finding(_) => (
            tf("Suche Sprachserver für {} …", &[slot.language.name()]),
            status::Action::None,
        ),
        State::Missing(missing) => missing_text(missing),
        State::Installing(_, progress) => (progress.clone(), status::Action::Cancel),
        State::Failed(message) => (message.clone(), status::Action::Retry),
        State::Running(server) => {
            let name = server.label().to_string();
            match server.status() {
                Status::Starting => (tf("{} startet …", &[&name]), status::Action::None),
                Status::Restarting { .. } => (tf("{} startet neu …", &[&name]), status::Action::None),
                Status::Failed => (tf("{} ist wiederholt abgestürzt", &[&name]), status::Action::Restart),
                Status::Stopping | Status::Stopped => (tf("{} ist beendet", &[&name]), status::Action::Restart),
                Status::Running => {
                    let busy = slot.progress.borrow().values().next().map(|(_, text)| text.clone());
                    let message = slot.message.borrow().clone();
                    let text = match (busy, message) {
                        (Some(busy), _) => format!("{name}: {busy}"),
                        (None, Some(message)) => format!("{name}: {message}"),
                        (None, None) => name,
                    };
                    (text, status::Action::None)
                }
            }
        }
    }
}

pub(crate) fn missing_text(missing: &NotFound) -> (String, status::Action) {
    let not_on_path = |program: &str| {
        tf(
            "Kein Sprachserver für {}: {} fehlt auf dem PATH der Login-Shell",
            &[missing.language.name(), program],
        )
    };
    if missing.in_copy {
        return (
            tf(
                "Kein Sprachserver für {} in einem entfernten Arbeitsbereich",
                &[missing.language.name()],
            ),
            status::Action::None,
        );
    }
    match (missing.missing, missing.install, missing.hint) {
        (Some("node"), Some(_), _) => (
            tf(
                "{} fehlt – mit Node.js in den App-Ordner installieren?",
                &[&missing.program],
            ),
            status::Action::Install,
        ),
        (Some(tool), ..) => (not_on_path(tool), status::Action::None),
        (None, Some(_), _) => (
            tf("{} fehlt – in den App-Ordner installieren?", &[&missing.program]),
            status::Action::Install,
        ),
        (None, None, Some(hint)) => (
            tf("{} fehlt – installieren mit „{}“", &[&missing.program, hint]),
            status::Action::None,
        ),
        (None, None, None) => (not_on_path(&missing.program), status::Action::None),
    }
}

#[cfg(test)]
mod tests;
