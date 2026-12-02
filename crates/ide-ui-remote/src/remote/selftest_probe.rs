//! What the self-test reads of remote workspaces and answers their sheets with.

use super::{Remote, Remotes};
use crate::{ask, sheet};

impl Remotes {
    /// Answers the question of ssh a sheet asks now with `text`, as typing it and the first button would, or cancels
    /// with `None`; its heading, if one asked.
    pub fn answer_shown(&self, text: Option<&str>) -> Option<String> {
        ask::answer_shown(&self.shared, text)
    }

    /// Fills the sheet that asks for a machine with `values` for host, port, user, password and folder and presses its
    /// first button, or with `None` its second; whether one asked.
    pub fn fill_shown(&self, values: Option<&[&str]>) -> bool {
        sheet::fill_shown(&self.shared, values)
    }
}

impl Remote {
    /// The programs it stands in for there, sorted, for the self-test.
    pub fn stand_ins(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.bin)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|name| !name.starts_with('.'))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}
