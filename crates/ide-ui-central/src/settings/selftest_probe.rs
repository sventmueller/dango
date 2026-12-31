//! What the self-test reads from and does with the page, kept out of its production code.

use super::*;

impl CentralPage {
    /// The settings the page shows.
    pub(crate) fn shown(&self) -> Option<CentralSettings> {
        self.settings(CentralSettings::clone)
    }

    /// Whether the page names an agent that answers.
    pub(crate) fn names_operator(&self) -> bool {
        let offered = self.ivars().shown.borrow().offered();
        offered.is_some_and(|offered| offered.picked.is_some())
    }

    /// Switches the central workspace on or off, as its switch does.
    pub(crate) fn turn(&self, on: bool) {
        self.edit(Edit::Switch(on));
    }

    /// Lets it see the project named `name`, or no longer, as the project's switch does; whether there is one.
    pub(crate) fn let_see(&self, name: &str, on: bool) -> bool {
        let workspace = self.settings(|settings| {
            let choice = settings.choices.iter().find(|choice| choice.name == name)?;
            Some(choice.workspace.clone())
        });
        let Some(workspace) = workspace.flatten() else {
            return false;
        };
        self.edit(Edit::Project { workspace, on });
        true
    }
}

impl CentralPage {
    /// Presses the sheet's "Fertig", as far as it can be pressed; whether it could.
    pub(crate) fn finish_set_up(&self) -> bool {
        let can = (self.ivars().shown.borrow().offered()).is_some_and(|offered| offered.picked.is_some());
        if can {
            self.finish();
        }
        can
    }

    /// Closes the sheet as "Abbrechen" does.
    pub(crate) fn give_up(&self) {
        self.close_sheet();
    }

    /// The names of the agents and models to choose from.
    pub(crate) fn offers(&self) -> Vec<String> {
        let Some(offered) = self.ivars().shown.borrow().offered() else {
            return Vec::new();
        };
        let agents = offered.agents.into_iter().map(|agent| agent.name);
        agents
            .chain(offered.models.into_iter().map(|(_, title)| title))
            .collect()
    }
}
