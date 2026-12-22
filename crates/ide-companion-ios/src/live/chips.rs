//! The terminals of a workspace as the switcher over the keys names them.

use ide_companion::{Session, Status, agent_colour};

/// The most characters of a name.
const LONGEST: usize = 16;

/// A terminal to switch to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Chip {
    pub(super) id: String,
    /// What the terminal is called; the title of its own screen.
    pub(super) title: String,
    /// What the chip shows, which tells it from the others.
    pub(super) name: String,
    /// The agent that runs in it.
    pub(super) agent: Option<String>,
    pub(super) waits: bool,
    pub(super) current: bool,
}

/// The chips of `terminals`, `current` marked; `agent_name` names an agent by its id. Equal names are numbered.
pub(super) fn chips(terminals: &[Session], current: &str, agent_name: impl Fn(&str) -> String) -> Vec<Chip> {
    let mut chips: Vec<Chip> = terminals
        .iter()
        .map(|session| {
            let command = session.detail.split_whitespace().next().unwrap_or_default();
            let agent = agent_colour(command).map(|_| command.to_owned());
            Chip {
                id: session.id.clone(),
                title: session.title.clone(),
                name: agent.as_deref().map_or_else(|| short(&session.title), &agent_name),
                agent,
                waits: session.status == Status::Waiting,
                current: session.id == current,
            }
        })
        .collect();
    let names: Vec<String> = chips.iter().map(|chip| chip.name.clone()).collect();
    for (at, chip) in chips.iter_mut().enumerate() {
        if names.iter().filter(|name| **name == chip.name).count() > 1 {
            let nth = names[..=at].iter().filter(|name| **name == chip.name).count();
            chip.name = format!("{} {nth}", chip.name);
        }
    }
    chips
}

fn short(title: &str) -> String {
    if title.chars().count() <= LONGEST {
        return title.to_owned();
    }
    let start: String = title.chars().take(LONGEST - 1).collect();
    format!("{}…", start.trim_end())
}
