//! What the status bar says about a language server, and the action it offers.

use std::path::Path;
use std::rc::Rc;

use ide_lsp::checks::{Linter, Stand};
use ide_lsp::{Install, Language, NotFound, Progress, Standing, Status, Step};
use splat_i18n::{t, tf};

use crate::editor::Editor;
use crate::held::servers::{Slot, State};
use crate::held::status;
use crate::keys::TOOL_LICENSES;
use crate::languages::{language_in, language_of};
use crate::packaged;
use crate::servers::{serves, slot};
use crate::state::State as LspState;

/// What the status bar of an editor shows, the first of these that there is.
pub(crate) enum Shown {
    /// The app loads tools by itself for the first time (E545).
    FirstTools,
    /// A server that is missing, installing or failed, or a second one with a notice.
    Slot(Rc<Slot>),
    /// The installation of a tool without a server of its own.
    Tool(Install),
    /// The checker without a server of its own that ran for the file (E547).
    Check(Linter, Stand),
    Nothing,
}

/// What the status bar of `view`, in the window of `root`, shows.
pub(crate) fn shown(state: &LspState, view: &dyn Editor, root: &Path) -> Shown {
    if state
        .first_tools
        .borrow()
        .as_ref()
        .is_some_and(|project| project.starts_with(root))
    {
        return Shown::FirstTools;
    }
    if let Some(slot) = wanting_slot(state, view, root) {
        return Shown::Slot(slot);
    }
    let path = view.document().path().map(Path::to_path_buf);
    if let Some(what) = path.as_deref().and_then(|path| installing_beside(state, path)) {
        return Shown::Tool(what);
    }
    let checks = state.checks.borrow();
    if let Some((linter, stand)) = path.as_deref().and_then(|path| checks.stand(path))
        && *stand != Stand::Done
    {
        return Shown::Check(linter, stand.clone());
    }
    main_slot(state, view, root).map_or(Shown::Nothing, Shown::Slot)
}

/// The tool beside the server of `path` whose installation runs or failed.
fn installing_beside(state: &LspState, path: &Path) -> Option<Install> {
    let (language, _) = language_of(state, path)?;
    let place = (path.parent()?.to_path_buf(), language.name().to_string());
    let looked = state.looked_for_tools.borrow();
    let missed = looked.get(&place).into_iter().flatten().copied();
    let run_by_server = ide_lsp::helpers(&language).iter().map(|tool| Install::Tool(*tool));
    let installs = state.installs.borrow();
    missed
        .chain(run_by_server)
        .find(|what| !matches!(installs.standing(*what), Standing::Idle))
}

/// What the status bar of `view` says about its server and tools, and the action its button offers.
pub(crate) fn server_status(state: &LspState, view: &dyn Editor) -> (String, status::Action) {
    if language_in(state, view).is_none() {
        return (String::new(), status::Action::None);
    }
    let root = view.project_root();
    let shown = root.as_deref().map(|root| shown(state, view, root));
    let text = match (shown, root) {
        (Some(Shown::FirstTools), _) => {
            let text = t("Was eine Sprache zum Prüfen und Formatieren braucht, wird beim Öffnen einer Datei geladen.");
            return (text.to_string(), status::Action::Settings);
        }
        (Some(Shown::Slot(slot)), _) => return slot_status(state, &slot),
        (Some(Shown::Tool(what)), _) => return tool_status(what, &state.installs.borrow().standing(what)),
        (Some(Shown::Check(linter, stand)), _) => check_text(linter, &stand),
        (_, None) => t("Sprachserver nur in einem Ordner").to_string(),
        (_, Some(root)) if !serves(&root) => t("Sprachserver aus: Ordner nicht vertraut").to_string(),
        (_, Some(_)) => String::new(),
    };
    (text, status::Action::None)
}

/// What the status bar says about the installation of `what`, which stands beside a server, and its action.
pub(crate) fn tool_status(what: Install, standing: &Standing) -> (String, status::Action) {
    let action = match standing {
        Standing::Idle => status::Action::None,
        Standing::Running(_) => status::Action::Cancel,
        Standing::Failed(_) => status::Action::Retry,
    };
    let text = standing_text(standing).unwrap_or_default();
    (named(what, &text), action)
}

/// `text` about the installation of `what`, with its name.
fn named(what: Install, text: &str) -> String {
    match what {
        Install::Tool(tool) => format!("{}: {text}", tool.pin().name),
        _ => text.to_string(),
    }
}

/// What the status bar says about a checker without a server of its own.
fn check_text(linter: Linter, stand: &Stand) -> String {
    match stand {
        Stand::Running => tf("{} prüft …", &[linter.name()]),
        Stand::Failed(why) => tf("{} ist gescheitert: {}", &[linter.name(), why]),
        Stand::Missing => tf("{} fehlt – installieren mit „{}“", &[linter.name(), linter.hint()]),
        Stand::Done => String::new(),
    }
}

/// The second servers the user declined to install, by name, which the status bar no longer offers.
pub(crate) const DECLINED: ide_core::settings::Key<Vec<String>> =
    ide_core::settings::Key::user("companionsDeclined", ide_core::settings::Sharing::PerMac, Vec::new);

/// The main slot of `view`.
fn main_slot(state: &LspState, view: &dyn Editor, root: &Path) -> Option<Rc<Slot>> {
    let main = view.lsp().borrow().slot;
    main.and_then(|id| slot(state, root, id))
}

/// The slot of `view` that wants attention: the main one while it is missing, installing or failed, else a second server
/// that is missing, installing, failed or has a notice (E140).
fn wanting_slot(state: &LspState, view: &dyn Editor, root: &Path) -> Option<Rc<Slot>> {
    let main = main_slot(state, view, root).filter(|main| {
        matches!(
            &*main.state.borrow(),
            State::Missing(_) | State::Installing(_) | State::InstallFailed(..) | State::Failed(_)
        )
    });
    if main.is_some() {
        return main;
    }
    let companions: Vec<u64> = view.lsp().borrow().companions.iter().map(|(id, _)| *id).collect();
    let declined = ide_core::settings::Settings::load_user().get(&DECLINED);
    companions
        .into_iter()
        .filter_map(|id| slot(state, root, id))
        .find(|companion| {
            let notice = companion.message.borrow().is_some();
            match &*companion.state.borrow() {
                State::Missing(_) => !declined.iter().any(|name| name == companion.language.name()),
                State::Installing(_) | State::InstallFailed(..) | State::Failed(_) => true,
                State::Running(_) => notice,
                State::Finding(_) => false,
            }
        })
}

pub(crate) fn slot_status(state: &LspState, slot: &Slot) -> (String, status::Action) {
    match &*slot.state.borrow() {
        State::Finding(_) if let Language::Packaged(server) = &slot.language => {
            (packaged::looking(state, server), status::Action::None)
        }
        State::Finding(_) => (
            tf("Suche Sprachserver für {} …", &[slot.language.name()]),
            status::Action::None,
        ),
        State::Missing(missing) => missing_text(missing),
        State::Installing(what) => {
            let text = standing_text(&state.installs.borrow().standing(*what));
            let text = text.unwrap_or_else(|| t("Installiere …").to_string());
            (beside(slot, *what, text), status::Action::Cancel)
        }
        State::InstallFailed(what, why) => (beside(slot, *what, failed_text(why)), status::Action::Retry),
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

/// `text` about the installation of `what` for `slot`, with its name unless it is the document's main server.
fn beside(slot: &Slot, what: Install, text: String) -> String {
    if slot.language.is_companion() {
        named(what, &text)
    } else {
        text
    }
}

fn failed_text(why: &str) -> String {
    tf("Installation fehlgeschlagen: {}", &[why])
}

/// What an installation says about itself: how far it is, or why it failed; `None` when there is none.
pub fn standing_text(standing: &Standing) -> Option<String> {
    match standing {
        Standing::Idle => None,
        Standing::Running(progress) => Some(
            progress
                .as_ref()
                .map_or_else(|| t("Installiere …").to_string(), progress_text),
        ),
        Standing::Failed(why) => Some(failed_text(why)),
    }
}

fn progress_text(progress: &Progress) -> String {
    match progress {
        Progress::Step(Step::Verifying) => t("Installation: prüfe die Prüfsumme …").to_string(),
        Progress::Step(Step::Unpacking) => t("Installation: entpacke …").to_string(),
        Progress::Step(Step::Running | Step::Done) => t("Installiere …").to_string(),
        Progress::Bytes {
            done,
            total: Some(total),
        } if *total > 0 => tf(
            "Installation: lade herunter … {} %",
            &[&(done.saturating_mul(100) / total).to_string()],
        ),
        Progress::Step(Step::Downloading) | Progress::Bytes { .. } => t("Installation: lade herunter …").to_string(),
        Progress::Output(line) => {
            let line: String = line.chars().take(80).collect();
            tf("Installiere … {}", &[&line])
        }
    }
}

/// Whether the user has yet to accept the license of `what` (E556).
pub(crate) fn unlicensed(what: Install) -> bool {
    let Install::Tool(tool) = what else { return false };
    tool.consent().is_some_and(|consent| {
        !ide_core::settings::Settings::load_user()
            .get(&TOOL_LICENSES)
            .contains(&consent)
    })
}

/// What the status bar says about the missing server, and what its button does about it.
pub(crate) fn missing_text(missing: &NotFound) -> (String, status::Action) {
    let program = missing.program.as_str();
    let not_on_path = |program: &str| {
        tf(
            "Kein Sprachserver für {}: {} fehlt auf dem PATH der Login-Shell",
            &[missing.language.name(), program],
        )
    };
    if missing.in_copy {
        let text = tf(
            "Kein Sprachserver für {} in einem entfernten Arbeitsbereich",
            &[missing.language.name()],
        );
        return (text, status::Action::None);
    }
    if let Some(what) = missing.installable() {
        if unlicensed(what) {
            let action = match crate::host::license_dialog() {
                Some(_) => status::Action::Install,
                None => status::Action::None,
            };
            return (tf("{} fehlt – die Lizenz ist noch nicht bestätigt", &[program]), action);
        }
        let text = match missing.missing {
            Some(_) => tf("{} fehlt – mit Node.js in den App-Ordner installieren?", &[program]),
            None => tf("{} fehlt – in den App-Ordner installieren?", &[program]),
        };
        return (text, status::Action::Install);
    }
    let text = match (missing.missing, missing.hint) {
        (Some(needed), Some(hint)) => match missing.install {
            Some(Install::Tool(tool)) if let Some(toolchain) = tool.pin().toolchain => {
                let (major, minor) = toolchain.at_least;
                tf(
                    "{} ab Version {} fehlt – installieren mit „{}“",
                    &[needed, &format!("{major}.{minor}"), hint],
                )
            }
            _ => tf("{} fehlt – installieren mit „{}“", &[needed, hint]),
        },
        (None, Some(hint)) => tf("{} fehlt – installieren mit „{}“", &[program, hint]),
        (Some(needed), None) => not_on_path(needed),
        (None, None) => not_on_path(program),
    };
    (text, status::Action::None)
}

#[cfg(test)]
mod tests;
