//! Which agents a tab can run. Looking for them reads the login shell's PATH and the folders there, which would hold up
//! a menu that asks as it validates, so a search runs on a thread of its own.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_ui_common::util::main_soon;
use objc2::MainThreadMarker;

use crate::{AcpAgent, Agent, State};

/// How long a search waits for the login shell's environment, which names the PATH it looks along.
const ENVIRONMENT: Duration = Duration::from_secs(15);

/// The agents of the "+" menu's presets, Codex and OpenCode among them, in the order `open_preset` counts.
pub(crate) fn preset_agents() -> Vec<(Agent, AcpAgent)> {
    AcpAgent::menu()
}

/// Whether `agent` is installed and set up, as the menus of new tabs list only such agents: its program is there
/// outside every project, or the own agent has a provider.
pub fn installed(agent: &Agent) -> bool {
    #[cfg(feature = "own-agent")]
    if agent.is_own() {
        return crate::own::set_up();
    }
    let env = &ide_ui_common::workspace_host::environment(Duration::ZERO)[..];
    agent.installed(env, &ide_core::home())
}

/// The agents of the "+" menu's presets that are installed and offered, with their place among all presets.
pub fn installed_presets() -> Vec<(usize, String)> {
    preset_agents()
        .into_iter()
        .enumerate()
        .filter(|(_, (agent, _))| agent.offered() && installed(agent))
        .map(|(index, (agent, _))| (index, agent.name().to_string()))
        .collect()
}

/// The agents of the "+" menu's presets in its order, each with whether it can be opened: it is there or can be
/// installed.
pub fn preset_menu_agents() -> Vec<(Agent, bool)> {
    let env = &ide_ui_common::workspace_host::environment(Duration::ZERO)[..];
    let cwd = &ide_core::home();
    preset_agents()
        .into_iter()
        .map(|(agent, acp)| {
            let usable = !matches!(
                ide_session::install::availability(&acp, env, cwd),
                ide_session::install::Availability::Unavailable(_)
            );
            (agent, usable)
        })
        .collect()
}

/// The agents of the "+" menu's presets, and whether each can be opened: it is there or can be installed.
pub fn preset_menu() -> Vec<(String, bool)> {
    let env = &ide_ui_common::workspace_host::environment(Duration::ZERO)[..];
    let cwd = &ide_core::home();
    preset_agents()
        .into_iter()
        .map(|(agent, acp)| {
            let usable = !matches!(
                ide_session::install::availability(&acp, env, cwd),
                ide_session::install::Availability::Unavailable(_)
            );
            (agent.name().to_string(), usable)
        })
        .collect()
}

/// Claude's own program on the login shell's PATH in `env` or where its installer puts it.
pub fn claude_program(env: &[(String, String)]) -> Option<std::path::PathBuf> {
    ide_session::prepare::find_claude(env)
}

/// The agents a new tab in the workspace at `base` can run, in the order the menu lists them: Claude, Codex and
/// OpenCode where their programs are on the login shell's PATH outside `base` or installed by the app, then the ACP
/// agents found there, then those the app installed from the registry; each only while the settings offer it. Found
/// once per base path until [`agents_changed`]; what is found before the login shell's environment is known stands in
/// until a search on a thread of its own replaces it once it is.
pub fn agents(base: &Path) -> Vec<Agent> {
    let state = crate::host::state();
    if let (Some(found), search) = state.offered.lookup(base) {
        if search {
            look_for(&state, base);
        }
        return found;
    }
    let found = find_agents(base);
    let known = ide_ui_common::workspace_host::try_environment(Duration::ZERO).is_some();
    state.offered.keep(base, found.clone(), known);
    if !known {
        look_for(&state, base);
    }
    found
}

/// [`agents`] without looking for the programs on this thread, as a menu that validates asks: what was found last, or
/// `None` while a search on a thread of its own looks for them; `state` is the app's state of the agent tabs.
pub fn agents_found(state: &Rc<State>, base: &Path) -> Option<Vec<Agent>> {
    let (found, search) = state.offered.lookup(base);
    if search {
        look_for(state, base);
    }
    found
}

/// Has [`agents`] look for the programs again: the login shell's PATH became known, the settings or a remote
/// workspace's connection changed, or an agent was installed, updated or rolled back, or the registry fetched.
pub fn agents_changed() {
    crate::host::state().offered.clear();
}

/// How often [`agents`] looked for the programs, for the self-test.
#[cfg(feature = "selftest")]
pub(crate) static SEARCHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn find_agents(base: &Path) -> Vec<Agent> {
    #[cfg(feature = "selftest")]
    SEARCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let env = &crate::environment::environment_for(base, Duration::ZERO)[..];
    let mut agents: Vec<Agent> = [Agent::Claude, Agent::Codex, Agent::OpenCode]
        .into_iter()
        .filter(|agent| agent.offered() && agent.installed(env, base))
        .collect();
    agents.extend(
        AcpAgent::presets()
            .into_iter()
            .map(Agent::Acp)
            .filter(|agent| agent.offered() && agent.installed(env, base)),
    );
    // The agents the app installed live on this Mac; a remote workspace has only those on the other machine.
    if ide_remote::registry::bin_for(base).is_none() {
        agents.extend(
            AcpAgent::installed_entries()
                .into_iter()
                .map(Agent::Acp)
                .filter(|agent| agent.offered() && agent.installed(env, base)),
        );
    }
    agents
}

/// Looks for the agents of `base` on a thread of its own, once the login shell's environment is known or the wait for
/// it ended, unless a search for it runs already; what it finds goes to the `offered` agents of `state`.
fn look_for(state: &Rc<State>, base: &Path) {
    let offered = &state.offered;
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let Some(ticket) = offered.begin(base) else { return };
    let searched = ticket.clone();
    let at = base.to_path_buf();
    let back = MainThreadBound::new(state.clone(), mtm);
    let started = ide_ui_common::util::spawn_with("agent-search", back, move |back| {
        let known = ide_ui_common::workspace_host::try_environment(ENVIRONMENT).is_some();
        let agents = find_agents(&at);
        main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                let found = Some((agents, known));
                back.into_inner(mtm).offered.end(&at, &searched, found);
            }
        });
    });
    if let Err((_, why)) = started {
        offered.end(base, &ticket, None);
        ide_core::diag::report("looking for the agents", &why);
    }
}
