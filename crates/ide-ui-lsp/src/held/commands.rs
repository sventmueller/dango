//! What the editors held when a server was asked for something, and the commands the servers still run, whose edits
//! come back on their own.

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use ide_lsp::Server;
use ide_ui_common::text_view::EditorSerial;

/// The open editors as a server that is asked for an edit knows them, each with its file and version, for an answer
/// that names no version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Asked(pub(crate) Vec<(EditorSerial, PathBuf, i32)>);

/// The commands the servers have not answered yet, the oldest first.
pub(crate) struct Commands<S = Server> {
    running: Vec<(Weak<()>, S, Asked)>,
}

impl<S> Default for Commands<S> {
    fn default() -> Self {
        Commands { running: Vec::new() }
    }
}

impl<S> Commands<S> {
    /// `server` is sent a command while the editors are as `asked`; the command counts as running while
    /// what this answers is held.
    pub(crate) fn sent(&mut self, server: S, asked: Asked) -> Arc<()> {
        let running = Arc::new(());
        self.running.push((Arc::downgrade(&running), server, asked));
        running
    }

    /// The editors as the oldest running command of the server `of` tells found them, once: its later edits build on
    /// the first, which changed the versions itself.
    pub(crate) fn take(&mut self, of: impl Fn(&S) -> bool) -> Option<Asked> {
        self.running.retain(|(running, ..)| running.strong_count() > 0);
        let at = self.running.iter().position(|(_, server, _)| of(server))?;
        Some(self.running.remove(at).2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_edit_of_a_running_command_is_held_to_the_moment_it_was_sent() {
        let asked = |version| Asked(vec![(EditorSerial::new(1), "/nowhere/a.rs".into(), version)]);
        let mut commands = Commands::default();
        let _go = commands.sent("go", asked(1));
        let _first = commands.sent("rust", asked(2));
        let last = commands.sent("rust", asked(3));
        assert_eq!(commands.take(|server| *server == "rust"), Some(asked(2)));
        drop(last);
        assert_eq!(commands.take(|server| *server == "rust"), None, "answered");
        assert_eq!(commands.take(|server| *server == "go"), Some(asked(1)));
        assert_eq!(commands.take(|server| *server == "go"), None, "its next edit");
    }
}
