//! Installing the tools of a language: without asking when a file is opened in a trusted folder (E545), else when
//! `asked` hands on a click of the user. Each tool is installed once however many
//! windows wait for it; what failed is tried again only on a click.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_core::settings::{Settings, StateKey};
use ide_lsp::{Begun, Install, Language, Progress, Standing, Tool, Trigger};

use crate::LspState;
use crate::chosen::choices;
use crate::editor::Editor;
use crate::held::servers::{Follower, Slot, State};
use crate::host;
use crate::keys::{INSTALL_ON_OPEN, TOOL_LICENSES};
use crate::languages::registry;
use crate::refreshing::refresh_slot;
use crate::running::{end, find};
use crate::servers::{slot, views_of};
use crate::standing::{DECLINED, unlicensed};

/// Runs `missing` off the main thread and hands what it finds to `then` on the main thread.
pub(crate) fn look(
    state: &LspState,
    name: &str,
    missing: impl FnOnce() -> Vec<Install> + Send + 'static,
    then: impl FnOnce(&LspState, Vec<Install>) + Send + 'static,
) {
    let way = state.way();
    let looked = ide_ui_common::util::spawn(name, move || {
        let missing = missing();
        if missing.is_empty() {
            return;
        }
        way.soon(move |state| then(state, missing));
    });
    if let Err(why) = looked {
        ide_ui_common::diag::report("looking for a language's tools", why);
    }
}

/// Whether opening a file of the window of `folder` may install something: in a trusted folder of this Mac, unless the
/// user switched it off; on a remote workspace's copy only a click does.
fn unasked(folder: &Path) -> bool {
    host::is_trusted(folder) && host::copy_of(folder).is_none() && Settings::load_user().get(&INSTALL_ON_OPEN)
}

/// The search for the server of slot `id` of the window of `folder` ended while a file of its language is open: a
/// missing server is installed, and `update`, the newer version of one that runs.
pub(crate) fn found(state: &LspState, folder: &Path, id: u64, update: Option<Install>, follower: &Follower) {
    let Some(slot) = slot(state, folder, id) else { return };
    if views_of(folder, id).is_empty() || !unasked(folder) {
        return;
    }
    if let Some(what) = missing(&slot).or(update) {
        begin(state, what, &slot.root, Trigger::Opened, follower);
    }
}

/// What may be installed for `slot` without asking.
fn missing(slot: &Slot) -> Option<Install> {
    let State::Missing(missing) = &*slot.state.borrow() else {
        return None;
    };
    let what = missing.installable().filter(|what| !unlicensed(*what))?;
    let declined = slot.language.is_companion()
        && Settings::load_user()
            .get(&DECLINED)
            .iter()
            .any(|name| name == slot.language.name());
    (!declined).then_some(what)
}

/// The file `path` in `language` was opened in `view`, in the window of `folder`: what its servers miss that were
/// looked for before is installed, and the checkers and formatters it asks for.
pub(crate) fn opened(
    state: &LspState,
    view: &dyn Editor,
    folder: &Path,
    path: &Path,
    language: &Language,
    follower: &Follower,
) {
    if !path.starts_with(folder) || !unasked(folder) {
        return;
    }
    let slots: Vec<u64> = {
        let view_state = view.lsp().borrow();
        let beside = view_state.companions.iter().map(|(id, _)| *id);
        view_state.slot.into_iter().chain(beside).collect()
    };
    for slot in slots.into_iter().filter_map(|id| slot(state, folder, id)) {
        if let Some(what) = missing(&slot) {
            begin(state, what, &slot.root, Trigger::Opened, follower);
        }
    }
    let place = (
        path.parent().unwrap_or(folder).to_path_buf(),
        language.name().to_string(),
    );
    if state.looked_for_tools.borrow().contains_key(&place) {
        return;
    }
    state.looked_for_tools.borrow_mut().insert(place.clone(), Vec::new());
    let choices = choices(folder);
    let (language, path, root) = (language.clone(), path.to_path_buf(), folder.to_path_buf());
    let (trusted, follower) = (root.clone(), follower.clone());
    look(
        state,
        "lsp-side-tools",
        move || registry().missing_side_tools(&language, &path, &trusted, &choices),
        move |state, missing| {
            state.looked_for_tools.borrow_mut().insert(place, missing.clone());
            for what in missing {
                begin(state, what, &root, Trigger::Opened, &follower);
            }
        },
    );
}

/// Asks for the installation of `what` for the project at `project`, and shows how it stands.
pub(crate) fn begin(state: &LspState, what: Install, project: &Path, trigger: Trigger, follower: &Follower) {
    let begun = state.installs.borrow_mut().begin(what, project, trigger);
    if let Begun::Started(cancel) = begun {
        if trigger == Trigger::Opened {
            say_first_tools(state, project);
        }
        let project = project.to_path_buf();
        let consents = Settings::load_user().get(&TOOL_LICENSES);
        let (way, theirs) = (state.way(), follower.clone());
        let started = ide_ui_common::util::spawn("lsp-install", move || {
            let installer = registry()
                .installer(Arc::new(ide_net::Http::new("language server installer")))
                .loading_node()
                .with_consents(consents)
                .for_project(project);
            let result = installer.install(what, &cancel, &mut |progress| {
                way.soon(move |state| progressed(state, what, progress));
            });
            let result = result.map(|_| ()).map_err(|error| Explained::of(&error));
            way.soon(move |state| ended(state, what, result, &theirs));
        });
        if let Err(why) = started {
            return ended(state, what, Err(why), follower);
        }
    }
    show(state, what);
}

/// Whether the status bar said once that the app loads tools by itself.
const FIRST_TOOLS_SAID: StateKey<bool> = StateKey::new("toolsHintShown", || false);

/// How long the status bar says so.
const FIRST_TOOLS_TIME: Duration = Duration::from_secs(20);

/// The app loads a tool by itself for the project at `project`: the very first time, the status bars of its window say
/// so for a while and lead to the settings.
fn say_first_tools(state: &LspState, project: &Path) {
    let mut kept = ide_core::settings::State::load_user();
    if kept.get(&FIRST_TOOLS_SAID) {
        return;
    }
    ide_ui_common::unsaved::kept("remembering a hint", kept.set(&FIRST_TOOLS_SAID, &true));
    *state.first_tools.borrow_mut() = Some(project.to_path_buf());
    refresh_all(state);
    let way = state.way();
    ide_ui_common::util::main_after(FIRST_TOOLS_TIME, move || {
        way.with(hide_first_tools);
    });
}

pub(crate) fn hide_first_tools(state: &LspState) {
    if state.first_tools.borrow_mut().take().is_some() {
        refresh_all(state);
    }
}

fn refresh_all(state: &LspState) {
    for view in host::all_editors() {
        crate::status::refresh_in(state, &*view);
    }
}

fn progressed(state: &LspState, what: Install, progress: Progress) {
    if state.installs.borrow_mut().progressed(what, progress) {
        show(state, what);
    }
}

/// The installation of `what` ended with `result`: the slots that waited for it look for their server again, and those
/// whose server runs it start anew to find it.
fn ended(state: &LspState, what: Install, result: Result<(), Explained>, follower: &Follower) {
    if let Err(why) = &result {
        ide_ui_common::diag::report("installing a tool", &why.0);
    }
    let installed = result.is_ok();
    state.installs.borrow_mut().ended(what, result);
    if !installed {
        return show(state, what);
    }
    if !has_slot(what) {
        refresh_all(state);
    }
    for (folder, slot) in slots(state) {
        let waited = matches!(&*slot.state.borrow(), State::Installing(own) if *own == what);
        let runs_it = matches!(&*slot.state.borrow(), State::Running(_)) && is_helper(&slot.language, what);
        if runs_it {
            end(state, &slot);
        }
        if waited || runs_it {
            find(state, &folder, &slot, follower);
            refresh_slot(state, &folder, slot.id);
        }
    }
    host::tools_changed();
}

/// Whether the server of `language` runs the tool `what` itself.
pub(crate) fn is_helper(language: &Language, what: Install) -> bool {
    ide_lsp::helpers(language)
        .iter()
        .any(|tool| Install::Tool(*tool) == what)
}

/// Every slot of every window with the window's folder.
pub(crate) fn slots(state: &LspState) -> Vec<(std::path::PathBuf, std::rc::Rc<Slot>)> {
    let workspaces = state.lsp_workspaces.workspaces.borrow();
    workspaces
        .iter()
        .flat_map(|workspace| {
            let slots = workspace.slots.borrow().clone();
            slots.into_iter().map(|slot| (workspace.root.clone(), slot))
        })
        .collect()
}

/// Every slot that waits for `what`, and its editors' status bars, shows how the installation stands.
fn show(state: &LspState, what: Install) {
    let standing = state.installs.borrow().standing(what);
    for (folder, slot) in slots(state) {
        if follow(&slot, what, &standing) {
            refresh_slot(state, &folder, slot.id);
        }
    }
    if !has_slot(what) {
        refresh_all(state);
    }
    host::tools_changed();
}

/// Whether slots wait for `what` and show how its installation stands, as they do for servers.
fn has_slot(what: Install) -> bool {
    !matches!(what, Install::Tool(Tool::Prettier | Tool::ShellCheck | Tool::Shfmt))
}

/// Brings `slot` in line with the `standing` of the installation of `what`; whether it waits for that.
fn follow(slot: &Slot, what: Install, standing: &Standing) -> bool {
    let waits = match &*slot.state.borrow() {
        State::Missing(missing) => missing.installable() == Some(what),
        State::Installing(own) | State::InstallFailed(own, _) => *own == what,
        _ => false,
    };
    if waits {
        match standing {
            Standing::Idle => {}
            Standing::Running(_) => *slot.state.borrow_mut() = State::Installing(what),
            Standing::Failed(why) => *slot.state.borrow_mut() = State::InstallFailed(what, why.clone()),
        }
    }
    waits
}

#[cfg(test)]
mod tests;
