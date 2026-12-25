//! Starting a thread in a worktree of its own from the "+" menu: a sheet asks for its title, then the worktree is made
//! on the git lane, after which `crate::worktrees` opens the thread there.

use ide_ui_agent::Agent;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::scale;
use ide_ui_common::ui_size::scaled;
use objc2::MainThreadOnly;
use objc2_app_kit::NSTextField;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::t;

use super::WindowController;
use crate::util::ns;

/// The agents a worktree thread can run, in the order of the "In eigenem Worktree" menu, and whether each can be
/// opened now, as the agents of the "+" menu are: the own agent once it has a model. The menu, its check and the
/// start all read this list.
pub(crate) fn agents() -> Vec<(Agent, bool)> {
    let presets = ide_ui_agent::preset_menu_agents();
    let own = (Agent::Own, ide_ui_agent::own_agent::default_choice().is_some());
    std::iter::once((Agent::Claude, true))
        .chain(presets)
        .chain(std::iter::once(own))
        .filter(|(agent, _)| agent.offered())
        .collect()
}

/// Whether the window can start a worktree thread: its folder is trusted and a repository with a commit.
pub(crate) fn can_start(controller: &WindowController) -> bool {
    controller.folder().is_trusted() && ide_ui_git::has_commit(controller.context().git(), controller)
}

/// Asks for the title of a thread of the agent at `index` of [`agents`], then makes its worktree and opens the
/// thread there.
pub(crate) fn ask_and_open(controller: &WindowController, index: usize) {
    let Some(window) = controller.window() else { return };
    let Some((agent, true)) = agents().into_iter().nth(index) else {
        return;
    };
    if !can_start(controller) {
        return;
    }
    let mtm = controller.mtm();
    let field = NSTextField::textFieldWithString(&ns(""), mtm);
    field.setPlaceholderString(Some(&ns(t("Titel, etwa „Login reparieren“"))));
    scale::follow(&field);
    field.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(scaled(300.0), scaled(24.0)),
    ));
    let alert = Alert::new(mtm, t("Thread in eigenem Worktree"))
        .informative(t(
            "Der Thread arbeitet auf einem eigenen Branch in einer eigenen Kopie des Repositorys. Deine Arbeitskopie bleibt unberührt, bis du seine Änderungen im Git-Panel übernimmst.",
        ))
        .button(t("Starten"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&field)
        .focus(&field);
    let target = objc2::rc::Weak::from(controller);
    alert.sheet(&window, move |response| {
        let typed = field.stringValue().to_string();
        if first(response)
            && let Some(controller) = target.load()
        {
            start(&controller, typed.trim(), &agent);
        }
    });
}

fn start(controller: &WindowController, title: &str, agent: &Agent) {
    let title = if title.is_empty() {
        t("Worktree-Thread").to_string()
    } else {
        title.to_string()
    };
    ide_ui_git::create_tree(controller.context().git(), controller, title, agent.id().to_string());
}
