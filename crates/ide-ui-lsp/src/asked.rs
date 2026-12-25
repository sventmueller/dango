//! What the user asks for with a click on a language's tools, in the editor's status bar or on the page that lists them:
//! installing, cancelling, removing, and looking for a server again.

use std::path::Path;

use ide_core::settings::Settings;
use ide_extensions::ExtensionId;
use ide_lsp::{Install, Language, Standing, Tool, Trigger};
use ide_ui_common::util::main_soon;
use splat_i18n::{t, tf};

use crate::LspState;
use crate::editor::Editor;
use crate::events::Events;
use crate::held::servers::{Slot, State};
use crate::held::status;
use crate::install::{begin, hide_first_tools, is_helper, look, slots};
use crate::keys::TOOL_LICENSES;
use crate::languages::registry;
use crate::refreshing::refresh_slot;
use crate::running::{end, find};
use crate::servers::{serving_root, slot};
use crate::standing::{DECLINED, Shown, shown, slot_status, tool_status, unlicensed};
use crate::{engine, host};

/// The button in the status bar of `view` was pressed: install, cancel, or start the server again.
pub fn status_action(view: &dyn Editor) {
    let Some(root) = serving_root(view) else { return };
    let state = host::state();
    let slot = match shown(&state, view, &root) {
        Shown::Slot(slot) => slot,
        Shown::FirstTools => {
            hide_first_tools();
            return host::show_tools_page();
        }
        Shown::Tool(what) => {
            let standing = state.installs.borrow().standing(what);
            match tool_status(what, &standing).1 {
                status::Action::Cancel => state.installs.borrow().cancel(what),
                status::Action::Retry => begin(&state, what, &root, Trigger::Click, &Events),
                _ => {}
            }
            return;
        }
        Shown::Check(..) | Shown::Nothing => return,
    };
    let id = slot.id;
    let action = slot_status(&state, &slot).1;
    match action {
        status::Action::Install if slot.language.is_companion() => {
            if ask_companion(view, &slot.language) {
                install(&state, Some(view), &slot);
            }
        }
        status::Action::Install => install(&state, Some(view), &slot),
        status::Action::Cancel => {
            if let State::Installing(what) = &*slot.state.borrow() {
                state.installs.borrow().cancel(*what);
            }
        }
        status::Action::Retry if matches!(&*slot.state.borrow(), State::InstallFailed(..)) => {
            install(&state, Some(view), &slot);
        }
        status::Action::Retry if matches!(slot.language, Language::Packaged(_)) => look_again(&state, &root, &slot),
        status::Action::Retry => find(&root, &slot, &Events),
        status::Action::Restart => {
            if let State::Running(server) = &*slot.state.borrow() {
                server.restart();
            }
        }
        status::Action::Settings | status::Action::None => {}
    }
    refresh_slot(&state, &root, id);
}

/// Looks anew for the server of `slot` in the window of `folder` after the user asked for it; a right they refused is
/// asked for again.
fn look_again(state: &LspState, folder: &Path, slot_of: &Slot) {
    let Language::Packaged(server) = &slot_of.language else {
        return;
    };
    let Some(extension) = ExtensionId::new(&server.extension) else {
        return;
    };
    let (engine, folder, id) = (state.packaged.engine.clone(), folder.to_path_buf(), slot_of.id);
    ide_core::thread::detach_or_run("extensions", move || {
        if let Some(extensions) = engine::opened(&engine) {
            for right in engine::refused(&extensions.rights(&extension)) {
                if let Err(error) = extensions.revoke(&extension, Some(&right)) {
                    ide_core::diag::report("forgetting a refused right", error);
                }
            }
            engine::tell_rights(&extensions, &extension);
        }
        main_soon(move || {
            let state = host::state();
            if let Some(slot) = slot(&state, &folder, id) {
                find(&folder, &slot, &Events);
                refresh_slot(&state, &folder, id);
            }
        });
    });
}

/// Asks once for the app whether to install the second server `language`: install, never ask again, or not now.
fn ask_companion(view: &dyn Editor, language: &Language) -> bool {
    use ide_ui_common::alert::{Alert, Role};
    use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn};
    let answer = Alert::new(crate::editor::marker(view), &tf("{} installieren?", &[language.name()]))
        .informative(&tf(
            "{} läuft neben dem Sprachserver der Datei und gilt danach für alle Projekte.",
            &[language.name()],
        ))
        .button(t("Installieren"), Role::Plain)
        .button(t("Nicht mehr fragen"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .run_modal();
    if answer == NSAlertSecondButtonReturn {
        let mut settings = Settings::load_user();
        let mut declined = settings.get(&DECLINED);
        declined.push(language.name().to_string());
        ide_ui_common::unsaved::kept("remembering a declined server", settings.set(&DECLINED, &declined));
    }
    answer == NSAlertFirstButtonReturn
}

/// Whether the license of `what` is accepted, asking the user if the app can; the answer is remembered (E556).
fn licensed(view: Option<&dyn Editor>, what: Install) -> bool {
    if !unlicensed(what) {
        return true;
    }
    let (Install::Tool(tool), Some(dialog)) = (what, host::license_dialog()) else {
        return false;
    };
    let accepted = dialog(view, tool);
    if let Some(consent) = tool.consent().filter(|_| accepted) {
        let mut settings = Settings::load_user();
        let mut consents = settings.get(&TOOL_LICENSES);
        consents.push(consent);
        ide_ui_common::unsaved::kept(
            "remembering an accepted license",
            settings.set(&TOOL_LICENSES, &consents),
        );
    }
    accepted
}

/// Installs what the slot misses, after the user asked for it in the status bar of `view`, with the checkers its server
/// runs, which a remote workspace's copy gets no other way.
pub(crate) fn install(state: &LspState, view: Option<&dyn Editor>, slot: &Slot) {
    let what = match &*slot.state.borrow() {
        State::Missing(missing) => missing.installable(),
        State::InstallFailed(what, _) => Some(*what),
        _ => None,
    };
    let Some(what) = what else { return };
    if !licensed(view, what) {
        return;
    }
    begin(state, what, &slot.root, Trigger::Click, &Events);
    let (language, root) = (slot.language.clone(), slot.root.clone());
    look(
        "lsp-helpers",
        move || registry().missing_helpers(&language),
        move |state, missing| {
            for what in missing {
                begin(state, what, &root, Trigger::Click, &Events);
            }
        },
    );
}

/// How the installation of `what` stands, for a page that lists the tools.
pub fn tool_standing(what: Install) -> Standing {
    host::state().installs.borrow().standing(what)
}

/// The user asked for `what` on a page that lists the tools; whether it is being installed, which a license that is not
/// accepted prevents.
pub fn install_tool(what: Install) -> bool {
    if !licensed(None, what) {
        return false;
    }
    begin(&host::state(), what, &ide_core::paths::home(), Trigger::Click, &Events);
    true
}

/// Stops the installation of `what`.
pub fn cancel_tool(what: Install) {
    host::state().installs.borrow().cancel(what);
}

/// Stops the servers `tool` brings and removes it from the tools folder; it comes back only on a click or after the app
/// started again. An app that lists the tools hears of the end through its `Host`.
pub fn remove_tool(tool: Tool) {
    let state = host::state();
    let what = Install::Tool(tool);
    state.installs.borrow_mut().removed(what);
    let stopped: Vec<_> = slots(&state)
        .into_iter()
        .filter(|(_, slot)| slot.language.tool() == Some(tool) || is_helper(&slot.language, what))
        .filter(|(_, slot)| matches!(&*slot.state.borrow(), State::Running(_)))
        .map(|(folder, slot)| {
            end(&state, &slot);
            (folder, slot.id)
        })
        .collect();
    let removed = ide_ui_common::util::spawn("lsp-remove", move || {
        if let Err(error) = ide_lsp::remove_tool(registry().tools(), tool) {
            ide_ui_common::diag::report("removing a tool", error);
        }
        main_soon(move || {
            let state = host::state();
            for (folder, id) in stopped {
                if let Some(slot) = slot(&state, &folder, id) {
                    find(&folder, &slot, &Events);
                    refresh_slot(&state, &folder, id);
                }
            }
            host::tools_changed();
        });
    });
    if let Err(why) = removed {
        ide_ui_common::diag::report("removing a tool", why);
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
