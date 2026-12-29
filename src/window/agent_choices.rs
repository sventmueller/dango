//! Which agents the "+" menu offers and the menus enable, read on a thread of its own: finding an agent looks along
//! the login shell's PATH and the own agent's keys in the keychain, which would hold up a menu as it opens. The menus
//! take what was read last, before the first read nothing but a note that the agents are looked for; each opening of
//! the "+" menu and each change of the agents reads again for the next.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use ide_ui_agent::Agent;

use crate::util::main_soon;
use crate::window::AppContext;
use ide_ui_common::reading::{Ended, Reading};

/// How long a read waits for the login shell's environment, which names the PATH the agents are looked for on.
const ENVIRONMENT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Default)]
pub(crate) struct AgentChoices {
    /// Nothing was read yet: the menus offer no agent and say they are looked for.
    pub(crate) unknown: bool,
    /// Claude's own program is there.
    pub(crate) claude: bool,
    /// The own agent has an endpoint to offer.
    pub(crate) own: bool,
    /// Each ACP preset's name and whether it can be opened: it is there or can be installed.
    pub(crate) presets: Vec<(String, bool)>,
    /// The ACP presets that are there, with their place among all presets.
    pub(crate) installed_presets: Vec<(usize, String)>,
    /// The agents of a thread in a worktree of its own, whether each can be opened now and whether it is there.
    pub(crate) worktree: Vec<(Agent, bool, bool)>,
}

impl AgentChoices {
    fn read() -> AgentChoices {
        let worktree = crate::window::worktree_thread::agents()
            .into_iter()
            .map(|(agent, usable)| {
                let installed = ide_ui_agent::installed(&agent);
                (agent, usable, installed)
            })
            .collect();
        AgentChoices {
            unknown: false,
            claude: offers(&Agent::Claude),
            own: offers(&Agent::Own),
            presets: ide_ui_agent::preset_menu(),
            installed_presets: ide_ui_agent::installed_presets(),
            worktree,
        }
    }
}

/// Whether the settings let the menus offer `agent` and it is there.
fn offers(agent: &Agent) -> bool {
    agent.offered() && ide_ui_agent::installed(agent)
}

/// The agents as read last, and the read that runs.
#[derive(Default)]
pub(crate) struct AgentChoicesCache {
    last: RefCell<Option<Rc<AgentChoices>>>,
    reading: RefCell<Reading<()>>,
}

/// What the menus offer now: what was read last, or, before the first read came, no agent while one starts.
pub(crate) fn now(context: &AppContext) -> Rc<AgentChoices> {
    if let Some(last) = context.agent_choices().last.borrow().as_ref() {
        return last.clone();
    }
    if !context.agent_choices().reading.borrow().is_running() {
        refresh(context);
    }
    Rc::new(AgentChoices {
        unknown: true,
        ..AgentChoices::default()
    })
}

/// What the menus of `controller`'s window offer now: in a remote workspace the agents installed on its machine,
/// whose stand-ins its connection wrote, without the own agent and threads in worktrees, which need the files here, and
/// while they are looked for no agent; elsewhere [`now`].
pub(crate) fn for_window(controller: &super::WindowController) -> Rc<AgentChoices> {
    if controller.workspace().is_central() {
        return Rc::default();
    }
    let choices = now(controller.context());
    match crate::window::remote_of(controller) {
        Some(remote) => Rc::new(
            match ide_ui_agent::agents_found(controller.context().agent(), &remote.base) {
                Some(installed) => there(&choices, &installed),
                None => AgentChoices {
                    unknown: true,
                    ..AgentChoices::default()
                },
            },
        ),
        None => choices,
    }
}

/// `choices` as a remote workspace whose machine has the agents `installed` offers them.
fn there(choices: &AgentChoices, installed: &[ide_ui_agent::Agent]) -> AgentChoices {
    let has = |name: &str| installed.iter().any(|agent| agent.name() == name);
    AgentChoices {
        unknown: choices.unknown,
        claude: installed.contains(&Agent::Claude),
        own: false,
        presets: choices
            .presets
            .iter()
            .map(|(name, _)| (name.clone(), has(name)))
            .collect(),
        installed_presets: choices
            .presets
            .iter()
            .enumerate()
            .filter(|(_, (name, _))| has(name))
            .map(|(index, (name, _))| (index, name.clone()))
            .collect(),
        worktree: Vec::new(),
    }
}

/// Reads the agents again on a thread of its own, for the menus' next opening.
pub(crate) fn refresh(context: &AppContext) {
    let cache = &context.agent_choices();
    let ticket = cache.reading.borrow_mut().begin();
    let Some(ticket) = ticket else { return };
    let started = crate::util::spawn("agent-choices", move || {
        crate::environment::wait(ENVIRONMENT);
        let read = AgentChoices::read();
        main_soon(move || {
            let Some(mtm) = ide_core::main_thread::marker() else {
                return;
            };
            let context = AppContext::get(mtm);
            let cache = &context.agent_choices();
            *cache.last.borrow_mut() = Some(Rc::new(read));
            let ended = cache.reading.borrow_mut().end(&ticket);
            if ended == (Ended::Current { again: true }) {
                refresh(&context);
            }
        });
    });
    if let Err(why) = started {
        cache.reading.borrow_mut().abandon();
        crate::diag::report("reading the agents", why);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_workspace_offers_the_agents_of_its_machine_and_nothing_that_needs_the_files_here() {
        let here = AgentChoices {
            unknown: false,
            claude: true,
            own: true,
            presets: vec![("Codex".into(), true), ("Gemini".into(), true)],
            installed_presets: vec![(0, "Codex".into()), (1, "Gemini".into())],
            worktree: vec![(Agent::Claude, true, true)],
        };
        let there = there(&here, &[Agent::Codex]);
        assert!(!there.claude, "Claude is on this Mac only");
        assert!(!there.own);
        assert_eq!(
            there.presets,
            [("Codex".to_string(), true), ("Gemini".to_string(), false)]
        );
        assert_eq!(there.installed_presets, [(0, "Codex".to_string())]);
        assert!(there.worktree.is_empty());
    }
}
