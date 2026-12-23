//! What the menu above the panel's list can start: the program of the editor in front, a configuration of
//! `launch.json`, or attaching to a process. `launch.json` is read, off the main thread, only once the panel
//! shows or a start needs it; a start of one of its configurations waits for that.

use std::cell::{Cell, RefCell};

use ide_core::explain::Explain;
use ide_core::lane::{READS, contained};
use ide_dap::{Entry, LaunchConfig, LaunchError, Variables};
use ide_ui_common::disk;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSMenuItem;
use splat_i18n::t;

use super::panel::{DebugPanel, with_panel};
use super::there::Place;

/// The tag of the menu's lines that start nothing; without one of their own they would share the first configuration's 0, and
/// selecting by tag would pick them instead.
const IDLE_TAG: isize = -4;

/// What the user chose to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    CurrentProgram,
    Attach,
    /// The configuration at this place of `launch.json`.
    Configured(usize),
}

impl Choice {
    fn tag(self) -> isize {
        match self {
            Choice::CurrentProgram => -1,
            Choice::Attach => -2,
            Choice::Configured(index) => isize::try_from(index).unwrap_or(-3),
        }
    }

    fn of_tag(tag: isize) -> Option<Choice> {
        match tag {
            -1 => Some(Choice::CurrentProgram),
            -2 => Some(Choice::Attach),
            tag => usize::try_from(tag).ok().map(Choice::Configured),
        }
    }

    /// The choice kept as `name`, while `entries` still has it; no name stands for the current program.
    fn kept(entries: &[Entry], name: Option<&str>) -> Choice {
        name.and_then(|name| entries.iter().position(|entry| entry.name == name))
            .map_or(Choice::CurrentProgram, Choice::Configured)
    }
}

/// The configurations of `launch.json`.
#[derive(Default)]
pub(crate) struct Configurations {
    entries: RefCell<Vec<Entry>>,
    /// Why `launch.json` could not be read, though it is there and may be.
    problem: RefCell<Option<String>>,
    asked: Cell<bool>,
    /// Counts the reads, so that the answer of one a later read overtook is dropped.
    round: Cell<u64>,
    loading: Cell<bool>,
    /// Whether what the menu shows starts once the read under way is over.
    start_due: Cell<bool>,
}

impl Configurations {
    /// Whether they were read, are being read, or were tried to be.
    pub(crate) fn were_read(&self) -> bool {
        self.asked.get()
    }

    /// A read starts, in place of one under way; its round.
    fn begin(&self) -> u64 {
        self.asked.set(true);
        self.loading.set(true);
        self.round.set(self.round.get() + 1);
        self.round.get()
    }

    /// Takes what the read `round` found; whether it was the newest.
    fn end(&self, round: u64, (entries, problem): Found) -> bool {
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
    fn holds(&self, choice: Option<Choice>, kept: Option<&str>) -> bool {
        let waits = self.loading.get() && choice != Some(Choice::Attach) && kept.is_some();
        if waits {
            self.start_due.set(true);
        }
        waits
    }

    fn name(&self, index: usize) -> Option<String> {
        self.entries.borrow().get(index).map(|entry| entry.name.clone())
    }

    /// The configuration at `index`, if it can be used.
    fn config(&self, index: usize) -> Option<LaunchConfig> {
        self.entries.borrow().get(index)?.config.clone().ok()
    }
}

/// The configurations to offer and what to say of a `launch.json` that could not be read.
type Found = (Vec<Entry>, Option<String>);

/// Reads the configurations of `launch.json` off the main thread and offers them once they are there.
pub(crate) fn load(panel: &DebugPanel) {
    let configurations = &panel.ivars().configurations;
    let round = configurations.begin();
    let place = Place::of(panel);
    // In a remote workspace the configurations name the folder there, and no variable of this Mac goes there.
    let variables = match place.server() {
        Some(server) => Variables {
            workspace_folder: server
                .there(panel.root())
                .map_or_else(|| panel.root().to_path_buf(), |folder| folder.components().collect()),
            ..Variables::default()
        },
        None => Variables {
            workspace_folder: panel.root().to_path_buf(),
            env: ide_ui_common::workspace_host::environment(std::time::Duration::ZERO),
            ..Variables::default()
        },
    };
    let (id, root, allowed) = (panel.id(), panel.root().to_path_buf(), place.allowed());
    let asked = disk::asked(
        &READS,
        READING,
        move || contained(|| read(ide_dap::launch_configs(&root, allowed, &variables))),
        move |found: Option<Found>| {
            let found = found.unwrap_or_else(|| {
                ide_core::diag::report(READING, "reading it panicked");
                Found::default()
            });
            with_panel(id, |panel| arrived(panel, round, found));
        },
    );
    if !asked {
        ide_core::main_thread::main_after(AGAIN, move || {
            with_panel(id, |panel| {
                if panel.ivars().configurations.round.get() == round {
                    load(panel);
                }
            });
        });
    }
}

/// How long the panel waits before it asks again when the disk's threads take no more questions.
const AGAIN: std::time::Duration = std::time::Duration::from_millis(200);

/// What the log calls the read.
const READING: &str = "reading launch.json";

/// The read `round` of `panel` found `found`: the menu offers it, and a start that waited for it goes ahead.
fn arrived(panel: &DebugPanel, round: u64, found: Found) {
    if !panel.ivars().configurations.end(round, found) {
        return;
    }
    fill(panel);
    if panel.ivars().configurations.start_due.take() {
        start(panel);
    }
}

fn read(launch: Result<Vec<Entry>, LaunchError>) -> Found {
    match launch {
        Ok(entries) => (entries, None),
        Err(LaunchError::Missing | LaunchError::Untrusted) => (Vec::new(), None),
        Err(error) => (Vec::new(), Some(error.explain())),
    }
}

/// Fills the menu with what was read, on the choice kept from the last time.
pub(crate) fn fill(panel: &DebugPanel) {
    let popup = &panel.ui().configurations;
    let mtm = panel.mtm();
    let Some(menu) = popup.menu() else { return };
    menu.removeAllItems();
    menu.setAutoenablesItems(false);
    let add = |title: &str, choice: Choice, enabled: bool| {
        let entry = ide_ui_common::util::item(mtm, title, None, "");
        entry.setTag(choice.tag());
        entry.setEnabled(enabled);
        menu.addItem(&entry);
    };
    let separator = || {
        let line = NSMenuItem::separatorItem(mtm);
        line.setTag(IDLE_TAG);
        menu.addItem(&line);
    };
    add(t("Aktuelles Programm debuggen"), Choice::CurrentProgram, true);
    let entries = panel.ivars().configurations.entries.borrow();
    let problem = panel.ivars().configurations.problem.borrow();
    if !entries.is_empty() || problem.is_some() {
        separator();
    }
    if let Some(problem) = problem.as_deref() {
        let entry = ide_ui_common::util::item(mtm, problem, None, "");
        entry.setTag(IDLE_TAG);
        entry.setEnabled(false);
        menu.addItem(&entry);
    }
    for (index, entry) in entries.iter().enumerate() {
        add(&entry.name, Choice::Configured(index), entry.config.is_ok());
    }
    separator();
    add(t("An Prozess anhängen …"), Choice::Attach, true);
    let kept = panel.read().configuration.clone();
    popup.selectItemWithTag(Choice::kept(&entries, kept.as_deref()).tag());
}

/// The user picked an entry of the menu; a configuration is kept for the next time.
pub(crate) fn chosen(panel: &DebugPanel) {
    let name = match Choice::of_tag(panel.ui().configurations.selectedTag()) {
        Some(Choice::Configured(index)) => panel.ivars().configurations.name(index),
        _ => None,
    };
    panel.model().configuration = name;
    panel.apply(vec![super::model::Effect::Save]);
}

/// Starts what the menu shows, once the configurations are read if it is one of them.
pub(crate) fn start_chosen(panel: &DebugPanel) {
    panel.configure();
    let choice = Choice::of_tag(panel.ui().configurations.selectedTag());
    let kept = panel.read().configuration.clone();
    if !panel.ivars().configurations.holds(choice, kept.as_deref()) {
        start(panel);
    }
}

fn start(panel: &DebugPanel) {
    match Choice::of_tag(panel.ui().configurations.selectedTag()) {
        Some(Choice::CurrentProgram) => panel.debug_current_program(),
        Some(Choice::Attach) => super::sheets::ask_attach(panel),
        Some(Choice::Configured(index)) => match panel.ivars().configurations.config(index) {
            Some(config) if config.process_pick => super::sheets::pick_process(panel, move |panel, pid| {
                panel.start_config(config.with_process(pid));
            }),
            Some(config) => panel.start_config(config),
            None => {}
        },
        None => {}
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
