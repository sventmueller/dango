//! What the menu above the panel's list can start: the program of the editor in front, a configuration of
//! `launch.json`, or attaching to a process. `launch.json` is read, off the main thread, only once the panel
//! shows or a start needs it; a start of one of its configurations waits for that.

use ide_core::lane::{READS, contained};
use ide_dap::Variables;
use ide_ui_common::disk;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSMenuItem;
use splat_i18n::t;

use super::configurations::{Choice, Ended, Found, IDLE_TAG, read};
use super::panel::DebugPanel;
use super::there::Place;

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
    let (handle, root, allowed) = (panel.handle(), panel.root().to_path_buf(), place.allowed());
    let answered = handle.clone();
    let asked = disk::asked(
        &READS,
        READING,
        move || contained(|| read(ide_dap::launch_configs(&root, allowed, &variables))),
        move |found: Option<Found>| {
            let found = found.unwrap_or_else(|| {
                ide_core::diag::report(READING, "reading it panicked");
                Found::default()
            });
            answered.with(|panel| arrived(panel, round, found));
        },
    );
    if !asked {
        ide_core::main_thread::main_after(AGAIN, move || {
            handle.with(|panel| {
                if panel.ivars().configurations.is_newest(round) {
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
    let Ended::Newest { start_due } = panel.ivars().configurations.end(round, found) else {
        return;
    };
    fill(panel);
    panel.ivars().agents.waiting.look(panel);
    if start_due {
        start(panel);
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

impl DebugPanel {
    /// The user picked an entry of the menu; a configuration is kept for the next time.
    pub(crate) fn chosen(&self) {
        let name = match Choice::of_tag(self.ui().configurations.selectedTag()) {
            Some(Choice::Configured(index)) => self.ivars().configurations.name(index),
            _ => None,
        };
        self.model().configuration = name;
        self.apply(vec![super::model::Effect::Save]);
    }

    /// Starts what the menu shows, once the configurations are read if it is one of them.
    pub(crate) fn start_chosen(&self) {
        self.configure();
        let choice = Choice::of_tag(self.ui().configurations.selectedTag());
        let kept = self.read().configuration.clone();
        if !self.ivars().configurations.holds(choice, kept.as_deref()) {
            start(self);
        }
    }
}
