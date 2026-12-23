//! What can be started: the program of the editor in front, a configuration of `launch.json`, or attaching to a
//! process, and where reading `launch.json` stands.

use std::cell::{Cell, RefCell};

use ide_core::explain::Explain;
use ide_dap::{Entry, LaunchConfig, LaunchError};

/// The tag of the menu's lines that start nothing; without one of their own they would share the first configuration's 0, and
/// selecting by tag would pick them instead.
pub(crate) const IDLE_TAG: isize = -4;

/// What the user chose to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    CurrentProgram,
    Attach,
    /// The configuration at this place of `launch.json`.
    Configured(usize),
}

impl Choice {
    pub(crate) fn tag(self) -> isize {
        match self {
            Choice::CurrentProgram => -1,
            Choice::Attach => -2,
            Choice::Configured(index) => isize::try_from(index).unwrap_or(-3),
        }
    }

    pub(crate) fn of_tag(tag: isize) -> Option<Choice> {
        match tag {
            -1 => Some(Choice::CurrentProgram),
            -2 => Some(Choice::Attach),
            tag => usize::try_from(tag).ok().map(Choice::Configured),
        }
    }

    /// The choice kept as `name`, while `entries` still has it; no name stands for the current program.
    pub(crate) fn kept(entries: &[Entry], name: Option<&str>) -> Choice {
        name.and_then(|name| entries.iter().position(|entry| entry.name == name))
            .map_or(Choice::CurrentProgram, Choice::Configured)
    }
}

/// The configurations of `launch.json`.
#[derive(Default)]
pub(crate) struct Configurations {
    pub(crate) entries: RefCell<Vec<Entry>>,
    /// Why `launch.json` could not be read, though it is there and may be.
    pub(crate) problem: RefCell<Option<String>>,
    asked: Cell<bool>,
    /// Counts the reads, so that the answer of one a later read overtook is dropped.
    pub(crate) round: Cell<u64>,
    loading: Cell<bool>,
    /// Whether what the menu shows starts once the read under way is over.
    pub(crate) start_due: Cell<bool>,
}

impl Configurations {
    /// Whether they were read, are being read, or were tried to be.
    pub(crate) fn were_read(&self) -> bool {
        self.asked.get()
    }

    /// A read starts, in place of one under way; its round.
    pub(crate) fn begin(&self) -> u64 {
        self.asked.set(true);
        self.loading.set(true);
        self.round.set(self.round.get() + 1);
        self.round.get()
    }

    /// Takes what the read `round` found; whether it was the newest.
    pub(crate) fn end(&self, round: u64, (entries, problem): Found) -> bool {
        if self.round.get() != round {
            return false;
        }
        self.loading.set(false);
        self.entries.replace(entries);
        self.problem.replace(problem);
        true
    }

    /// Whether a start of `choice` waits for the read under way, after which the menu shows the configuration `kept`
    /// from the last time.
    pub(crate) fn holds(&self, choice: Option<Choice>, kept: Option<&str>) -> bool {
        let waits = self.loading.get() && choice != Some(Choice::Attach) && kept.is_some();
        if waits {
            self.start_due.set(true);
        }
        waits
    }

    pub(crate) fn name(&self, index: usize) -> Option<String> {
        self.entries.borrow().get(index).map(|entry| entry.name.clone())
    }

    /// The configuration at `index`, if it can be used.
    pub(crate) fn config(&self, index: usize) -> Option<LaunchConfig> {
        self.entries.borrow().get(index)?.config.clone().ok()
    }
}

/// The configurations to offer and what to say of a `launch.json` that could not be read.
pub(crate) type Found = (Vec<Entry>, Option<String>);

pub(crate) fn read(launch: Result<Vec<Entry>, LaunchError>) -> Found {
    match launch {
        Ok(entries) => (entries, None),
        Err(LaunchError::Missing | LaunchError::Untrusted) => (Vec::new(), None),
        Err(error) => (Vec::new(), Some(error.explain())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> Entry {
        Entry {
            name: name.into(),
            config: Err(ide_dap::ConfigError::UnknownType("x".into())),
        }
    }

    #[test]
    fn every_choice_comes_back_from_its_tag_and_a_separator_is_none() {
        for choice in [
            Choice::CurrentProgram,
            Choice::Attach,
            Choice::Configured(0),
            Choice::Configured(7),
        ] {
            assert_eq!(Choice::of_tag(choice.tag()), Some(choice));
        }
        assert_eq!(Choice::of_tag(IDLE_TAG), None);
    }

    #[test]
    fn a_launch_json_that_cannot_be_read_says_so_and_a_missing_one_does_not() {
        assert!(read(Err(LaunchError::Io("denied".into()))).1.is_some());
        assert_eq!(read(Err(LaunchError::Missing)).1, None);
        assert_eq!(read(Err(LaunchError::Untrusted)).1, None);
    }

    #[test]
    fn only_the_newest_read_counts_and_a_reading_menu_counts_as_read() {
        let configurations = Configurations::default();
        assert!(!configurations.were_read());
        let first = configurations.begin();
        assert!(configurations.were_read());
        let second = configurations.begin();
        assert!(!configurations.end(first, (vec![entry("old")], None)));
        assert_eq!(configurations.name(0), None);
        assert!(configurations.end(second, (vec![entry("server")], None)));
        assert_eq!(configurations.name(0).as_deref(), Some("server"));
    }

    #[test]
    fn only_a_kept_configuration_waits_for_the_read_under_way() {
        let configurations = Configurations::default();
        let program = Some(Choice::CurrentProgram);
        assert!(!configurations.holds(program, Some("server")));
        let round = configurations.begin();
        assert!(!configurations.holds(Some(Choice::Attach), Some("server")));
        assert!(!configurations.holds(program, None));
        assert!(!configurations.start_due.get());
        assert!(configurations.holds(program, Some("server")));
        assert!(configurations.start_due.get());
        configurations.end(round, Found::default());
        assert!(!configurations.holds(Some(Choice::Configured(0)), Some("server")));
    }

    #[test]
    fn a_kept_configuration_that_is_gone_falls_back_to_the_current_program() {
        let entries = [entry("server"), entry("tests")];
        assert_eq!(Choice::kept(&entries, Some("tests")), Choice::Configured(1));
        assert_eq!(Choice::kept(&entries, Some("old")), Choice::CurrentProgram);
        assert_eq!(Choice::kept(&entries, None), Choice::CurrentProgram);
    }
}
