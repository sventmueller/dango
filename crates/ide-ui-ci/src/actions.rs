//! What an action of the CI panel acts on, the row it came from or the selection, and the list's context menu.

use ide_ci::{Item, Job, Run, State};
use ide_ui_common::panel::KeyedTree;
use ide_ui_common::util::{item, separator, set_target};
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem};

use super::model::Key;
use super::panel::CiPanel;
use super::rows::rules::{self, Command, Entry};

impl CiPanel {
    pub(crate) fn find_run(&self, id: u64) -> Option<Run> {
        rules::run(&self.read(), id).cloned()
    }

    pub(crate) fn find_job(&self, run: u64, job: u64) -> Option<Job> {
        rules::job(&self.read(), run, job).cloned()
    }

    /// What an action acts on: the context menu's row, else the selection.
    fn keys_for(&self, sender: Option<&AnyObject>) -> Vec<Key> {
        if sender.is_some_and(|s| s.downcast_ref::<NSMenuItem>().is_some()) {
            return self.read().menu_keys.clone();
        }
        KeyedTree::selected(&self.ui().outline)
    }

    /// The run an action means: the one of the row it came from, else the first run in `state` or still running.
    pub(crate) fn run_for(&self, sender: Option<&AnyObject>, state: State) -> Option<Run> {
        rules::run_meant(&self.read(), &self.keys_for(sender), state)
    }

    /// The job an action means: the one of the row it came from.
    pub(crate) fn job_for(&self, sender: Option<&AnyObject>) -> Option<Job> {
        rules::job_meant(&self.read(), &self.keys_for(sender))
    }

    /// The merge request or issue an action means: the one of the row it came from.
    pub(crate) fn item_for_action(&self, sender: Option<&AnyObject>) -> Option<Item> {
        rules::item_meant(&self.read(), &self.keys_for(sender))
    }

    /// Return or a double click: a job or step opens its log, a run or stage opens or closes.
    pub(crate) fn activate_row(&self, row: isize) {
        let outline = &self.ui().outline;
        match KeyedTree::key_at(outline, row) {
            Some(Key::Job(run, job) | Key::Step(run, job, _)) => self.open_log(self.find_job(run, job)),
            Some(Key::Item(number)) => {
                let url = rules::item(&self.read(), number).map(|item| item.url.clone());
                if let Some(url) = url {
                    self.open_url(&url);
                }
            }
            Some(Key::Run(_) | Key::Stage(..)) => KeyedTree::<Key>::toggle(outline, row),
            None => {}
        }
    }

    /// The context menu of the clicked row.
    pub(crate) fn fill_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        menu.setAutoenablesItems(false);
        let outline = &self.ui().outline;
        let Some(key) = KeyedTree::key_at(outline, outline.clickedRow()) else {
            return;
        };
        self.state().menu_keys = vec![key];
        let mtm = self.mtm();
        for line in self.menu_entries(key) {
            let Entry::Command {
                title,
                command,
                enabled,
            } = line
            else {
                menu.addItem(&separator(mtm));
                continue;
            };
            let entry = item(mtm, title, Some(action(command)), "");
            set_target(&entry, self);
            entry.setEnabled(enabled);
            menu.addItem(&entry);
        }
    }

    fn menu_entries(&self, key: Key) -> Vec<Entry> {
        let takes_orders = matches!(key, Key::Item(_)) && self.has_leitstand();
        rules::menu(&self.read(), key, takes_orders)
    }
}

fn action(command: Command) -> Sel {
    match command {
        Command::Rerun => sel!(ideCiRerun:),
        Command::RerunAll => sel!(ideCiRerunAll:),
        Command::Cancel => sel!(ideCiCancel:),
        Command::OpenWeb => sel!(ideCiOpenWeb:),
        Command::CopyLink => sel!(ideCiCopyLink:),
        Command::TakeAsOrder => sel!(ideCiTakeAsOrder:),
        Command::OpenLog => sel!(ideCiOpenLog:),
        Command::SendToAgent => sel!(ideCiSendToAgent:),
        Command::RetryJob => sel!(ideCiRetryJob:),
        Command::StartJob => sel!(ideCiStartJob:),
    }
}
